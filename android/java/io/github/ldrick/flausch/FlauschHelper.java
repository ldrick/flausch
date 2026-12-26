package io.github.ldrick.flausch;

import android.animation.ValueAnimator;
import android.app.Activity;
import android.app.ActivityManager;
import android.app.Application;
import android.app.Fragment;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorSpace;
import android.graphics.ImageDecoder;
import android.graphics.Rect;
import android.graphics.pdf.PdfRenderer;
import android.icu.text.DecimalFormatSymbols;
import android.icu.text.NumberFormat;
import android.icu.util.LocaleData;
import android.icu.util.ULocale;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.ext.SdkExtensions;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.Window;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import android.widget.PopupWindow;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.ByteBuffer;
import java.util.Locale;

/**
 * Java side of Flausch's Android integration. It is compiled to a dex file by build.rs, embedded
 * in the native library and loaded from memory at runtime (src/platform/android.rs), because
 * cargo-apk packages no Java code. Native methods are registered from Rust.
 */
public class FlauschHelper {
    static final int STATUS_OK = 0;
    static final int STATUS_CANCELLED = 1;
    static final int STATUS_FAILED = 2;

    private static final String PICKER_TAG = "flausch-document-picker";
    /** Longest edge of a stored photo in pixels, as {@code photo::MAX_EDGE}. */
    static final int MAX_PHOTO_EDGE = 2048;
    /** Size limits of what comes in from other apps: a PDF or an undecodable photo, and a backup. */
    static final long MAX_DOCUMENT_BYTES = 256L * 1024 * 1024;
    static final long MAX_BACKUP_BYTES = 4L * 1024 * 1024 * 1024;
    /** Holds the MediaStore entry a camera app is writing to, so it can be deleted if the app dies meanwhile. */
    static final String CAMERA_PENDING = "camera-pending.txt";

    private final Activity mActivity;

    public FlauschHelper(Activity activity) {
        mActivity = activity;
        deletePendingCameraEntry(activity);
        // The picker fragment's class cannot be found by the system class loader. Drop the saved
        // fragment state so a recreated activity does not try to instantiate it.
        activity.getApplication().registerActivityLifecycleCallbacks(new Application.ActivityLifecycleCallbacks() {
            @Override
            public void onActivitySaveInstanceState(Activity a, Bundle outState) {
                if (a == mActivity) {
                    outState.remove("android:fragments");
                }
            }

            @Override
            public void onActivityCreated(Activity a, Bundle savedInstanceState) {
            }

            @Override
            public void onActivityStarted(Activity a) {
            }

            @Override
            public void onActivityResumed(Activity a) {
                if (a == mActivity) {
                    onResumed();
                    mHandler.removeCallbacks(mHandleWatch);
                    mHandler.postDelayed(mHandleWatch, HANDLE_POLL_MS);
                }
            }

            @Override
            public void onActivityPaused(Activity a) {
                if (a == mActivity) {
                    mHandler.removeCallbacks(mHandleWatch);
                }
            }

            @Override
            public void onActivityStopped(Activity a) {
            }

            @Override
            public void onActivityDestroyed(Activity a) {
            }
        });
        mHandler.postDelayed(mHandleWatch, HANDLE_POLL_MS);
    }

    static native void onDocumentDone(int status, String text);

    static native void onResumed();

    static native void onVolumeKey(boolean up);

    private volatile boolean mVolumeKeys;
    private boolean mKeyProxy;

    /**
     * Handles a PDF opened with or shared to Flausch: copies it to {@code pdfPath} with its name in
     * {@code titlePath}, brings the app to the front and finishes this activity. Returns false if
     * the activity was not started for a document.
     */
    @SuppressWarnings("deprecation")
    public static boolean receiveDocument(Activity activity, String pdfPath, String titlePath) {
        Intent intent = activity.getIntent();
        String action = intent != null ? intent.getAction() : null;
        Uri uri;
        if (Intent.ACTION_VIEW.equals(action)) {
            uri = intent.getData();
        } else if (Intent.ACTION_SEND.equals(action)) {
            uri = intent.getParcelableExtra(Intent.EXTRA_STREAM);
        } else {
            return false;
        }
        // Only content from other apps: a file URI could make Flausch read its own private files.
        if (uri != null && !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) {
            Log.w("flausch", "ignoring " + uri.getScheme() + " URI");
            uri = null;
        }
        if (uri != null) {
            ContentResolver resolver = activity.getContentResolver();
            File part = new File(pdfPath + ".part");
            try (InputStream in = resolver.openInputStream(uri);
                    OutputStream out = new FileOutputStream(part)) {
                if (in == null) {
                    throw new IOException("cannot open " + uri);
                }
                copy(in, out, MAX_DOCUMENT_BYTES);
            } catch (Exception e) {
                Log.e("flausch", "cannot receive " + uri, e);
                part.delete();
            }
            if (part.exists()) {
                try (OutputStream out = new FileOutputStream(titlePath)) {
                    out.write(displayName(resolver, uri).getBytes("UTF-8"));
                } catch (Exception e) {
                    Log.e("flausch", "cannot write the title", e);
                }
                if (!part.renameTo(new File(pdfPath))) {
                    part.delete();
                }
            }
        }
        if (!showRunningApp(activity)) {
            Intent launch = activity.getPackageManager().getLaunchIntentForPackage(activity.getPackageName());
            if (launch != null) {
                launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
                activity.startActivity(launch);
            }
        }
        // Rust finishes the activity when android_main returns.
        return true;
    }

    /**
     * Brings a running Flausch to the front. A second NativeActivity must not start, because
     * the app runs one UI per process. Returns false if none is running.
     */
    private static boolean showRunningApp(Activity activity) {
        ActivityManager manager = activity.getSystemService(ActivityManager.class);
        boolean running = false;
        for (ActivityManager.AppTask task : manager.getAppTasks()) {
            try {
                ActivityManager.RecentTaskInfo info = task.getTaskInfo();
                if (info.taskId == activity.getTaskId()) {
                    // The app is below this activity in the same task and shows up once it finishes.
                    running |= info.numActivities > 1;
                } else if (info.numActivities > 0) {
                    task.moveToFront();
                    running = true;
                }
            } catch (IllegalArgumentException e) {
                // The task went away in the meantime.
            }
        }
        return running;
    }

    /**
     * Lets the volume keys count rows. Slint leaves them unhandled, so they reach the window
     * callback, which is wrapped once to catch them before the system changes the volume.
     */
    public void setVolumeKeys(boolean on) {
        mVolumeKeys = on;
        if (!on) {
            return;
        }
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (mKeyProxy) {
                    return;
                }
                mKeyProxy = true;
                final Window window = mActivity.getWindow();
                final Window.Callback original = window.getCallback();
                window.setCallback((Window.Callback) Proxy.newProxyInstance(
                        Window.Callback.class.getClassLoader(),
                        new Class<?>[] { Window.Callback.class },
                        new InvocationHandler() {
                            @Override
                            public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
                                if (mVolumeKeys && method.getName().equals("dispatchKeyEvent")
                                        && args[0] instanceof KeyEvent) {
                                    KeyEvent event = (KeyEvent) args[0];
                                    int code = event.getKeyCode();
                                    if (code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN) {
                                        if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                                            onVolumeKey(code == KeyEvent.KEYCODE_VOLUME_UP);
                                        }
                                        return true;
                                    }
                                }
                                try {
                                    return method.invoke(original, args);
                                } catch (InvocationTargetException e) {
                                    throw e.getCause();
                                }
                            }
                        }));
            }
        });
    }

    /**
     * Opens the system document picker for the comma-separated {@code mimeTypes} and copies the
     * chosen document to {@code destPath}.
     */
    public void pickDocument(String mimeTypes, String destPath) {
        showPicker(PickerFragment.create(PickerFragment.MODE_OPEN, mimeTypes, destPath, null));
    }

    /** Lets the user choose where to save {@code sourcePath}, suggesting {@code name}. */
    public void saveDocument(String sourcePath, String name, String mimeType) {
        showPicker(PickerFragment.create(PickerFragment.MODE_SAVE, mimeType, sourcePath, name));
    }

    /** Opens the photo picker and copies the chosen photo as a JPEG to {@code destPath}, see {@link #writePhoto}. */
    public void pickPhoto(String destPath) {
        showPicker(PickerFragment.create(PickerFragment.MODE_PHOTO, "image/*", destPath, null));
    }

    /** Lets the camera app take a photo and copies it like {@link #pickPhoto}. */
    public void takePhoto(String destPath) {
        showPicker(PickerFragment.create(PickerFragment.MODE_CAMERA, "image/jpeg", destPath, null));
    }

    public boolean hasCamera() {
        return mActivity.getPackageManager().hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY);
    }

    private void showPicker(final PickerFragment fragment) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                mActivity.getFragmentManager().beginTransaction()
                        .add(fragment, PICKER_TAG)
                        .commitAllowingStateLoss();
            }
        });
    }

    public void setKeepScreenOn(final boolean on) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (on) {
                    mActivity.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                } else {
                    mActivity.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
            }
        });
    }

    /**
     * False when animations are switched off ("Remove animations" in the accessibility settings, or an animator
     * duration scale of 0 in the developer options).
     */
    public boolean animationsEnabled() {
        return ValueAnimator.areAnimatorsEnabled();
    }

    /**
     * Whether the format locale measures in US units (ounces, yards). The measurement system of the regional
     * preferences comes as a "-u-ms-" extension, which ICU's LocaleData ignores; without one, ICU decides by
     * the region (en-DE is metric). The UK system counts as metric, since yarn is sold in grams and meters there.
     */
    public boolean usesUsUnits() {
        Locale locale = Locale.getDefault(Locale.Category.FORMAT);
        String system = locale.getUnicodeLocaleType("ms");
        if (system != null) {
            return system.equals("ussystem");
        }
        return LocaleData.getMeasurementSystem(ULocale.forLocale(locale)) == LocaleData.MeasurementSystem.US;
    }

    /**
     * How the format locale writes numbers, for Rust to read (`units::Numbers::from_samples`): the decimal and the
     * grouping separator, 1234, 12345 and 45 %, one per line. ICU knows where grouping starts (Spanish "1234").
     */
    public String numberFormat() {
        ULocale locale = ULocale.forLocale(Locale.getDefault(Locale.Category.FORMAT));
        DecimalFormatSymbols symbols = DecimalFormatSymbols.getInstance(locale);
        NumberFormat number = NumberFormat.getIntegerInstance(locale);
        return symbols.getDecimalSeparator() + "\n" + symbols.getGroupingSeparator() + "\n" + number.format(1234)
                + "\n" + number.format(12345) + "\n" + NumberFormat.getPercentInstance(locale).format(0.45);
    }

    /** A short vibration as for a key press, unless touch feedback is off in the system settings. */
    public void tapFeedback() {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                mActivity.getWindow().getDecorView().performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
            }
        });
    }

    /** A longer vibration when a row reminder is due, unless touch feedback is off in the system settings. */
    public void reminderFeedback() {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                mActivity.getWindow().getDecorView().performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
            }
        });
    }

    /** Dark status and navigation bar icons on a light background, light icons otherwise. */
    @SuppressWarnings("deprecation")
    public void setLightSystemBars(final boolean light) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                View decor = mActivity.getWindow().getDecorView();
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = decor.getWindowInsetsController();
                    if (controller != null) {
                        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                        controller.setSystemBarsAppearance(light ? mask : 0, mask);
                    }
                } else {
                    int mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                    int flags = decor.getSystemUiVisibility();
                    decor.setSystemUiVisibility(light ? flags | mask : flags & ~mask);
                }
            }
        });
    }

    /**
     * Hides the text cursor handles after a text field was focused from code, e.g. when a dialog
     * opens. Slint shows them because the last touch (on the button that opened the dialog) was a
     * tap, and hides them once text arrives from the keyboard. This sends the unchanged text through
     * Slint's own {@code SlintAndroidJavaHelper.updateText}, which has that effect. Tapping or
     * selecting text afterwards shows the handles as usual.
     *
     * Must be called after the field was focused: the runnable then runs after Slint passed the
     * current text to its input view.
     */
    /** Opens a web page in the browser. */
    public void openUrl(final String url) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    mActivity.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                } catch (ActivityNotFoundException e) {
                    Log.w("flausch", "no app opens " + url, e);
                }
            }
        });
    }

    public void hideTextHandles() {
        Runnable hide = new Runnable() {
            @Override
            public void run() {
                hideTextHandlesNow();
            }
        };
        mActivity.runOnUiThread(hide);
        // Slint registers a field that was just focused with the input method only afterwards, and shows the
        // handle again then (after a tap); hide it once more when that is done.
        mHandler.postDelayed(hide, 150);
    }

    /**
     * Hides the handles of Slint's text input (on the UI thread). {@code updateText} with the unchanged text makes
     * Slint forget that the last touch was a tap, so it doesn't show them again with the next update; {@code
     * hideCursor} hides them right away.
     */
    private void hideTextHandlesNow() {
        try {
            View input = findView(mActivity.getWindow().getDecorView(), "SlintInputView");
            if (input == null) {
                return;
            }
            Class<?> view = input.getClass();
            // In the same package as the input view (dev.slint.android since Slint 1.19).
            String name = view.getName();
            String helperName = name.substring(0, name.length() - "SlintInputView".length()) + "SlintAndroidJavaHelper";
            Class<?> helper = Class.forName(helperName, true, view.getClassLoader());
            Method update = helper.getMethod("updateText", String.class, int.class, int.class, int.class,
                    int.class);
            update.invoke(null, field(view, input, "mText"), field(view, input, "mCursorPosition"),
                    field(view, input, "mAnchorPosition"), 0, 0);
            view.getMethod("hideCursor").invoke(input);
        } catch (ReflectiveOperationException | RuntimeException e) {
            Log.w("flausch", "cannot hide the text handles", e);
        }
    }

    // The visible part of the form that scrolled last, from top to bottom of the window.
    private int mClipTop;
    private int mClipBottom;
    private final Runnable mClipHandles = new Runnable() {
        @Override
        public void run() {
            clipTextHandlesNow();
        }
    };

    /**
     * Hides the text handles if the cursor scrolled out of the visible part of a form, like Android's own text
     * fields. The handles are popup windows above the app, and Slint only hides them when the cursor leaves its own
     * field, not when the form scrolls the field away.
     */
    public void clipTextHandles(final int top, final int bottom) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                mClipTop = top;
                mClipBottom = bottom;
                clipTextHandlesNow();
                // Slint moves the handles with the next frame: check again where they ended up.
                mHandler.removeCallbacks(mClipHandles);
                mHandler.postDelayed(mClipHandles, 50);
            }
        });
    }

    private void clipTextHandlesNow() {
        try {
            View input = findView(mActivity.getWindow().getDecorView(), "SlintInputView");
            if (input == null) {
                return;
            }
            for (String name : new String[] {"mCursorHandle", "mLeftHandle", "mRightHandle"}) {
                Object handle = field(input.getClass(), input, name);
                if (handle == null || !((PopupWindow) field(handle.getClass(), handle, "mPopupWindow")).isShowing()) {
                    continue;
                }
                int y = (Integer) field(handle.getClass(), handle, "mCursorY");
                if (y < mClipTop || y > mClipBottom) {
                    hideTextHandlesNow();
                    return;
                }
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            Log.w("flausch", "cannot clip the text handles", e);
        }
    }

    // Android hides the cursor handle (the drop below the cursor) after a few seconds without input; Slint keeps
    // it until the next key. Every HANDLE_POLL_MS while the app is in front, this checks whether the cursor handle
    // shows and the text and cursor stayed the same, and hides it after HANDLE_TIMEOUT_MS.
    private static final int HANDLE_POLL_MS = 500;
    private static final int HANDLE_TIMEOUT_MS = 4000;
    private final Handler mHandler = new Handler(Looper.getMainLooper());
    private int mHandleShownMs;
    private Object mHandleText;
    private Object mHandleCursor;
    private final Runnable mHandleWatch = new Runnable() {
        @Override
        public void run() {
            checkCursorHandle();
            mHandler.postDelayed(this, HANDLE_POLL_MS);
        }
    };

    private void checkCursorHandle() {
        try {
            View input = findView(mActivity.getWindow().getDecorView(), "SlintInputView");
            Object handle = input == null ? null : field(input.getClass(), input, "mCursorHandle");
            PopupWindow popup = handle == null ? null : (PopupWindow) field(handle.getClass(), handle, "mPopupWindow");
            if (popup == null || !popup.isShowing()) {
                mHandleShownMs = 0;
                return;
            }
            Object text = field(input.getClass(), input, "mText");
            Object cursor = field(input.getClass(), input, "mCursorPosition");
            if (mHandleShownMs == 0 || !text.equals(mHandleText) || !cursor.equals(mHandleCursor)) {
                mHandleText = text;
                mHandleCursor = cursor;
                mHandleShownMs = HANDLE_POLL_MS;
                return;
            }
            mHandleShownMs += HANDLE_POLL_MS;
            if (mHandleShownMs >= HANDLE_TIMEOUT_MS) {
                mHandleShownMs = 0;
                hideTextHandlesNow();
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            // Slint's input view changed: keep its behavior.
            mHandler.removeCallbacks(mHandleWatch);
            Log.w("flausch", "cannot watch the text handles", e);
        }
    }

    // ---- Accessibility -------------------------------------------------------------------------
    //
    // Slint has no accessibility support on Android, so src/a11y.rs sends the accessible elements
    // as a flat list and they are exposed here as virtual views of the NativeActivity's content
    // view. Actions go back to Rust through onA11yAction.

    private static final int NODE_INTS = 7;
    private static final int KIND_TEXT = 0;
    private static final int KIND_BUTTON = 1;
    private static final int KIND_SWITCH = 2;
    private static final int KIND_CHECKBOX = 3;
    private static final int KIND_EDIT = 4;
    private static final int KIND_SLIDER = 5;
    private static final int KIND_IMAGE = 6;
    private static final int KIND_RADIO = 7;
    private static final int KIND_ITEM = 8;
    // Custom actions of KIND_ITEM, mirrored in src/a11y.rs.
    private static final int ACTION_MOVE_UP = 0x0ff00001;
    private static final int ACTION_MOVE_DOWN = 0x0ff00002;
    private static final int FLAG_ENABLED = 1;
    private static final int FLAG_CHECKABLE = 2;
    private static final int FLAG_CHECKED = 4;
    private static final int NO_NODE = Integer.MIN_VALUE;

    static native void onA11yState(boolean enabled);

    static native void onA11yAction(int id, int action, String text);

    static native void onA11yFocus(int id);

    private View mA11yHost;
    private int[] mNodes = new int[0];
    private String[] mTexts = new String[0];
    private int mFocused = NO_NODE;
    private int mHovered = NO_NODE;

    public void installAccessibility() {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                ViewGroup content = mActivity.findViewById(android.R.id.content);
                if (content == null || content.getChildCount() == 0) {
                    Log.w("flausch", "no content view for accessibility");
                    return;
                }
                mA11yHost = content.getChildAt(0);
                // Slint's input view lies on top of the content view and has nothing to say.
                for (int i = 1; i < content.getChildCount(); i++) {
                    content.getChildAt(i).setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
                }
                mA11yHost.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
                // The window's action bar lies hidden under the native surface; TalkBack must not read it.
                if (mActivity.getActionBar() != null) {
                    mActivity.getActionBar().hide();
                }
                final AccessibilityNodeProvider provider = new NodeProvider();
                mA11yHost.setAccessibilityDelegate(new View.AccessibilityDelegate() {
                    @Override
                    public AccessibilityNodeProvider getAccessibilityNodeProvider(View host) {
                        return provider;
                    }
                });
                // Slint consumes hover moves, but hover enter/exit reach the view, so touching
                // the screen in explore-by-touch mode focuses the node under the finger.
                mA11yHost.setOnHoverListener(new View.OnHoverListener() {
                    @Override
                    public boolean onHover(View v, MotionEvent event) {
                        return hover(event);
                    }
                });
                final AccessibilityManager manager =
                        (AccessibilityManager) mActivity.getSystemService(Context.ACCESSIBILITY_SERVICE);
                // Any accessibility service (TalkBack, Switch Access, Voice Access, UI tests).
                manager.addAccessibilityStateChangeListener(new AccessibilityManager.AccessibilityStateChangeListener() {
                    @Override
                    public void onAccessibilityStateChanged(boolean enabled) {
                        onA11yState(enabled);
                    }
                });
                onA11yState(manager.isEnabled());
            }
        });
    }

    /** {@code nodes} holds NODE_INTS ints per node, {@code texts} label and value per node. */
    public void updateAccessibility(final int[] nodes, final String texts, final boolean reset) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (mA11yHost == null) {
                    return;
                }
                int focusedIndex = indexOf(mFocused);
                String focusedText = focusedIndex >= 0 ? mTexts[focusedIndex * 2] + mTexts[focusedIndex * 2 + 1] : null;
                mNodes = nodes;
                mTexts = nodes.length == 0 ? new String[0] : texts.split("\u001f", -1);
                if (indexOf(mFocused) < 0) {
                    mFocused = NO_NODE;
                }
                if (indexOf(mHovered) < 0) {
                    mHovered = NO_NODE;
                }
                AccessibilityEvent changed = newEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
                changed.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE);
                changed.setSource(mA11yHost);
                send(changed);
                if (reset && mNodes.length > 0) {
                    focus(mNodes[0]);
                } else if (mFocused != NO_NODE && focusedText != null) {
                    int i = indexOf(mFocused);
                    if (!focusedText.equals(mTexts[i * 2] + mTexts[i * 2 + 1])) {
                        AccessibilityEvent event = nodeEvent(mFocused, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
                        event.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT);
                        send(event);
                    }
                }
            }
        });
    }

    @SuppressWarnings("deprecation")
    public void announce(final String text) {
        mActivity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (mA11yHost != null) {
                    mA11yHost.announceForAccessibility(text);
                }
            }
        });
    }

    private int indexOf(int id) {
        if (id == NO_NODE) {
            return -1;
        }
        for (int i = 0; i < mNodes.length / NODE_INTS; i++) {
            if (mNodes[i * NODE_INTS] == id) {
                return i;
            }
        }
        return -1;
    }

    private boolean hover(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_ENTER:
            case MotionEvent.ACTION_HOVER_MOVE: {
                int id = nodeAt((int) event.getX(), (int) event.getY());
                if (id != mHovered) {
                    int old = mHovered;
                    mHovered = id;
                    if (id != NO_NODE) {
                        send(nodeEvent(id, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER));
                    }
                    if (old != NO_NODE) {
                        send(nodeEvent(old, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT));
                    }
                }
                return true;
            }
            case MotionEvent.ACTION_HOVER_EXIT:
                if (mHovered != NO_NODE) {
                    send(nodeEvent(mHovered, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT));
                    mHovered = NO_NODE;
                }
                return true;
            default:
                return false;
        }
    }

    /** The smallest node at x, y (view coordinates). */
    private int nodeAt(int x, int y) {
        int best = NO_NODE;
        long bestArea = Long.MAX_VALUE;
        for (int i = 0; i < mNodes.length / NODE_INTS; i++) {
            int o = i * NODE_INTS;
            if (x >= mNodes[o + 1] && x < mNodes[o + 1] + mNodes[o + 3] && y >= mNodes[o + 2]
                    && y < mNodes[o + 2] + mNodes[o + 4]) {
                long area = (long) mNodes[o + 3] * mNodes[o + 4];
                if (area < bestArea) {
                    best = mNodes[o];
                    bestArea = area;
                }
            }
        }
        return best;
    }

    private void focus(int id) {
        if (mFocused == id) {
            return;
        }
        if (mFocused != NO_NODE) {
            send(nodeEvent(mFocused, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED));
        }
        mFocused = id;
        onA11yFocus(id);
        send(nodeEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED));
    }

    @SuppressWarnings("deprecation")
    private AccessibilityEvent newEvent(int type) {
        AccessibilityEvent event = AccessibilityEvent.obtain(type);
        event.setPackageName(mActivity.getPackageName());
        return event;
    }

    private AccessibilityEvent nodeEvent(int id, int type) {
        AccessibilityEvent event = newEvent(type);
        event.setSource(mA11yHost, id);
        int i = indexOf(id);
        if (i >= 0) {
            event.setClassName(className(mNodes[i * NODE_INTS + 5]));
            event.getText().add(mTexts[i * 2]);
            event.setEnabled((mNodes[i * NODE_INTS + 6] & FLAG_ENABLED) != 0);
        }
        return event;
    }

    private void send(AccessibilityEvent event) {
        ViewParent parent = mA11yHost.getParent();
        AccessibilityManager manager =
                (AccessibilityManager) mActivity.getSystemService(Context.ACCESSIBILITY_SERVICE);
        if (parent != null && manager.isEnabled()) {
            parent.requestSendAccessibilityEvent(mA11yHost, event);
        }
    }

    private static String className(int kind) {
        switch (kind) {
            case KIND_BUTTON:
            case KIND_ITEM:
                return "android.widget.Button";
            case KIND_SWITCH:
                return "android.widget.Switch";
            case KIND_CHECKBOX:
                return "android.widget.CheckBox";
            case KIND_EDIT:
                return "android.widget.EditText";
            case KIND_SLIDER:
                return "android.widget.SeekBar";
            case KIND_IMAGE:
                return "android.widget.ImageView";
            case KIND_RADIO:
                return "android.widget.RadioButton";
            default:
                return "android.widget.TextView";
        }
    }

    private class NodeProvider extends AccessibilityNodeProvider {
        @Override
        @SuppressWarnings("deprecation")
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
            View host = mA11yHost;
            if (id == HOST_VIEW_ID) {
                AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(host);
                host.onInitializeAccessibilityNodeInfo(info);
                for (int i = 0; i < mNodes.length / NODE_INTS; i++) {
                    info.addChild(host, mNodes[i * NODE_INTS]);
                }
                return info;
            }
            int i = indexOf(id);
            if (i < 0) {
                return null;
            }
            int o = i * NODE_INTS;
            int kind = mNodes[o + 5];
            int flags = mNodes[o + 6];
            String label = mTexts[i * 2];
            String value = mTexts[i * 2 + 1];

            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(host, id);
            info.setPackageName(mActivity.getPackageName());
            info.setClassName(className(kind));
            info.setParent(host);
            Rect bounds = new Rect(mNodes[o + 1], mNodes[o + 2], mNodes[o + 1] + mNodes[o + 3],
                    mNodes[o + 2] + mNodes[o + 4]);
            info.setBoundsInParent(bounds);
            int[] location = new int[2];
            host.getLocationOnScreen(location);
            bounds.offset(location[0], location[1]);
            info.setBoundsInScreen(bounds);
            info.setVisibleToUser(true);
            info.setEnabled((flags & FLAG_ENABLED) != 0);
            if ((flags & FLAG_CHECKABLE) != 0) {
                info.setCheckable(true);
                info.setChecked((flags & FLAG_CHECKED) != 0);
            }
            switch (kind) {
                case KIND_EDIT:
                    info.setEditable(true);
                    info.setFocusable(true);
                    info.setClickable(true);
                    info.setText(value.isEmpty() ? null : value);
                    info.setHintText(label);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT);
                    break;
                case KIND_SLIDER:
                    info.setContentDescription(label);
                    if (Build.VERSION.SDK_INT >= 30) {
                        info.setStateDescription(value);
                    } else {
                        info.setContentDescription(label + ", " + value);
                    }
                    info.setScrollable(true);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD);
                    break;
                case KIND_TEXT:
                    info.setText(label);
                    break;
                case KIND_IMAGE:
                    info.setContentDescription(label);
                    break;
                case KIND_ITEM: {
                    info.setText(label);
                    info.setClickable(true);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                    // The value holds the translated labels of the move actions.
                    String[] moves = value.split("\n", -1);
                    if (moves.length == 2) {
                        info.addAction(new AccessibilityNodeInfo.AccessibilityAction(ACTION_MOVE_UP, moves[0]));
                        info.addAction(new AccessibilityNodeInfo.AccessibilityAction(ACTION_MOVE_DOWN, moves[1]));
                    }
                    break;
                }
                default:
                    info.setText(label);
                    info.setClickable(true);
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                    break;
            }
            boolean focused = id == mFocused;
            info.setAccessibilityFocused(focused);
            info.addAction(focused ? AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
                    : AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
            return info;
        }

        @Override
        public boolean performAction(int id, int action, Bundle arguments) {
            if (id == HOST_VIEW_ID) {
                return mA11yHost.performAccessibilityAction(action, arguments);
            }
            if (indexOf(id) < 0) {
                return false;
            }
            switch (action) {
                case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS:
                    focus(id);
                    return true;
                case AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS:
                    if (mFocused == id) {
                        mFocused = NO_NODE;
                        onA11yFocus(NO_NODE);
                        send(nodeEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED));
                    }
                    return true;
                case AccessibilityNodeInfo.ACTION_CLICK:
                    onA11yAction(id, action, null);
                    send(nodeEvent(id, AccessibilityEvent.TYPE_VIEW_CLICKED));
                    return true;
                case AccessibilityNodeInfo.ACTION_SCROLL_FORWARD:
                case AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD:
                case ACTION_MOVE_UP:
                case ACTION_MOVE_DOWN:
                    onA11yAction(id, action, null);
                    return true;
                case AccessibilityNodeInfo.ACTION_SET_TEXT: {
                    CharSequence text = arguments == null ? null
                            : arguments.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE);
                    onA11yAction(id, action, text == null ? "" : text.toString());
                    return true;
                }
                default:
                    return false;
            }
        }
    }

    private static Object field(Class<?> type, Object object, String name) throws ReflectiveOperationException {
        Field field = type.getDeclaredField(name);
        field.setAccessible(true);
        return field.get(object);
    }

    private static View findView(View view, String className) {
        // The simple name: Slint's classes moved into a package (dev.slint.android) with 1.19.
        if (view.getClass().getSimpleName().equals(className)) {
            return view;
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = findView(group.getChildAt(i), className);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    public int pageCount(String path) throws IOException {
        try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(new File(path), ParcelFileDescriptor.MODE_READ_ONLY);
                PdfRenderer renderer = new PdfRenderer(fd)) {
            return renderer.getPageCount();
        }
    }

    /** Renders a page on white at the given width and returns RGBA bytes. */
    public byte[] renderPage(String path, int index, int width) throws IOException {
        try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(new File(path), ParcelFileDescriptor.MODE_READ_ONLY);
                PdfRenderer renderer = new PdfRenderer(fd);
                PdfRenderer.Page page = renderer.openPage(index)) {
            int height = Math.max(1, Math.round((float) width * page.getHeight() / page.getWidth()));
            Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            try {
                bitmap.eraseColor(Color.WHITE);
                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                ByteBuffer buffer = ByteBuffer.allocate(width * height * 4);
                bitmap.copyPixelsToBuffer(buffer);
                return buffer.array();
            } finally {
                bitmap.recycle();
            }
        }
    }

    /** Copies {@code in} to {@code out}; more than {@code limit} bytes fail. */
    static void copy(InputStream in, OutputStream out, long limit) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        long total = 0;
        int n;
        while ((n = in.read(buffer)) > 0) {
            total += n;
            if (total > limit) {
                throw new IOException("larger than " + limit + " bytes");
            }
            out.write(buffer, 0, n);
        }
    }

    /** Copies a picked document to {@code path} (at most {@code limit} bytes), or {@code path} to it when saving. */
    static void copyDocument(ContentResolver resolver, Uri uri, String path, boolean save, long limit) {
        String title = displayName(resolver, uri);
        try (InputStream in = save ? new FileInputStream(path) : resolver.openInputStream(uri);
                OutputStream out = save ? resolver.openOutputStream(uri, "wt") : new FileOutputStream(path)) {
            if (in == null || out == null) {
                throw new IOException("cannot open " + uri);
            }
            copy(in, out, save ? Long.MAX_VALUE : limit);
        } catch (Exception e) {
            onDocumentDone(STATUS_FAILED, e.toString());
            return;
        }
        onDocumentDone(STATUS_OK, title);
    }

    /**
     * Writes the image at {@code uri} as a JPEG to {@code path}: turned upright (ImageDecoder applies the EXIF
     * orientation), at most {@link #MAX_PHOTO_EDGE} pixels, on white instead of transparent, without metadata.
     * ImageDecoder also reads HEIC and WebP, which the Rust side can't. Files it can't decode are copied as they
     * are, so Rust tells that they are no photo.
     */
    static void writePhoto(ContentResolver resolver, Uri uri, String path) throws IOException {
        Bitmap bitmap;
        try {
            bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri),
                    new ImageDecoder.OnHeaderDecodedListener() {
                        @Override
                        public void onHeaderDecoded(ImageDecoder decoder, ImageDecoder.ImageInfo info,
                                ImageDecoder.Source source) {
                            int longest = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                            int sample = 1;
                            while (longest / (sample * 2) >= MAX_PHOTO_EDGE) {
                                sample *= 2;
                            }
                            decoder.setTargetSampleSize(sample);
                            decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                            decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB));
                        }
                    });
        } catch (ImageDecoder.DecodeException e) {
            Log.w("flausch", "cannot decode the photo", e);
            try (InputStream in = resolver.openInputStream(uri); OutputStream out = new FileOutputStream(path)) {
                if (in == null) {
                    throw new IOException("cannot open " + uri);
                }
                copy(in, out, MAX_DOCUMENT_BYTES);
            }
            return;
        }
        int width = bitmap.getWidth();
        int height = bitmap.getHeight();
        int longest = Math.max(width, height);
        if (longest > MAX_PHOTO_EDGE) {
            float scale = (float) MAX_PHOTO_EDGE / longest;
            Bitmap scaled = Bitmap.createScaledBitmap(bitmap, Math.max(1, Math.round(width * scale)),
                    Math.max(1, Math.round(height * scale)), true);
            bitmap.recycle();
            bitmap = scaled;
        }
        if (bitmap.hasAlpha()) {
            Bitmap opaque = Bitmap.createBitmap(bitmap.getWidth(), bitmap.getHeight(), Bitmap.Config.ARGB_8888);
            Canvas canvas = new Canvas(opaque);
            canvas.drawColor(Color.WHITE);
            canvas.drawBitmap(bitmap, 0, 0, null);
            bitmap.recycle();
            bitmap = opaque;
        }
        try (OutputStream out = new FileOutputStream(path)) {
            if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 90, out)) {
                throw new IOException("cannot encode the photo");
            }
        } finally {
            bitmap.recycle();
        }
    }

    /** Deletes the MediaStore entry left behind when the app died while the camera app was open. */
    static void deletePendingCameraEntry(final Context context) {
        final File marker = new File(context.getFilesDir(), CAMERA_PENDING);
        if (!marker.exists()) {
            return;
        }
        new Thread(new Runnable() {
            @Override
            public void run() {
                try (InputStream in = new FileInputStream(marker)) {
                    byte[] data = new byte[4096];
                    int n = in.read(data);
                    if (n > 0) {
                        context.getContentResolver().delete(Uri.parse(new String(data, 0, n, "UTF-8")), null, null);
                    }
                } catch (Exception e) {
                    Log.w("flausch", "cannot delete the camera entry", e);
                }
                marker.delete();
            }
        }).start();
    }

    static String displayName(ContentResolver resolver, Uri uri) {
        try (Cursor cursor = resolver.query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                String name = cursor.getString(0);
                if (name != null) {
                    return name;
                }
            }
        } catch (Exception e) {
            // Fall back to the URI below.
        }
        String segment = uri.getLastPathSegment();
        return segment != null ? segment : "document";
    }

    /**
     * Headless fragment that receives the picker result, because NativeActivity does not expose
     * onActivityResult. It opens a document and copies it to the app's file at {@code path}, creates one and
     * copies that file into it, or gets a photo from the photo picker or the camera app and writes it as a JPEG.
     */
    public static class PickerFragment extends Fragment {
        static final int MODE_OPEN = 0;
        static final int MODE_SAVE = 1;
        static final int MODE_PHOTO = 2;
        static final int MODE_CAMERA = 3;
        private static final int REQUEST_CODE = 4711;
        private static final String ARG_MODE = "mode";
        private static final String ARG_MIME = "mime";
        private static final String ARG_PATH = "path";
        private static final String ARG_NAME = "name";
        /** The MediaStore entry the camera app writes to. */
        private static final String ARG_OUTPUT = "output";

        public PickerFragment() {
        }

        static PickerFragment create(int mode, String mimeTypes, String path, String name) {
            PickerFragment fragment = new PickerFragment();
            Bundle args = new Bundle();
            args.putInt(ARG_MODE, mode);
            args.putString(ARG_MIME, mimeTypes);
            args.putString(ARG_PATH, path);
            args.putString(ARG_NAME, name);
            fragment.setArguments(args);
            return fragment;
        }

        @Override
        public void onCreate(Bundle savedInstanceState) {
            super.onCreate(savedInstanceState);
            Bundle args = getArguments();
            int mode = args.getInt(ARG_MODE);
            if (mode == MODE_PHOTO && photoPickerAvailable()) {
                Intent intent = new Intent(MediaStore.ACTION_PICK_IMAGES);
                intent.setType("image/*");
                try {
                    startActivityForResult(intent, REQUEST_CODE);
                    return;
                } catch (ActivityNotFoundException e) {
                    Log.w("flausch", "no photo picker", e);
                }
            }
            Intent intent;
            if (mode == MODE_CAMERA) {
                intent = cameraIntent();
                if (intent == null) {
                    return;
                }
            } else if (mode == MODE_SAVE) {
                intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(args.getString(ARG_MIME));
                intent.putExtra(Intent.EXTRA_TITLE, args.getString(ARG_NAME));
            } else {
                String[] mimeTypes = args.getString(ARG_MIME).split(",");
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                if (mimeTypes.length == 1) {
                    intent.setType(mimeTypes[0]);
                } else {
                    intent.setType("*/*");
                    intent.putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes);
                }
            }
            try {
                startActivityForResult(intent, REQUEST_CODE);
            } catch (ActivityNotFoundException | SecurityException e) {
                deleteCameraEntry();
                remove();
                onDocumentDone(STATUS_FAILED, e.toString());
            }
        }

        /** The system photo picker: on Android 13+, and on 11 and 12 through a system update. */
        private static boolean photoPickerAvailable() {
            return Build.VERSION.SDK_INT >= 33
                    || (Build.VERSION.SDK_INT >= 30 && SdkExtensions.getExtensionVersion(Build.VERSION_CODES.R) >= 2);
        }

        /**
         * Asks the camera app to write into a new entry of our own in MediaStore (Pictures/Flausch); owning it needs
         * no permission, and cargo-apk can't declare a FileProvider. The entry is deleted once the photo is copied.
         */
        private Intent cameraIntent() {
            ContentResolver resolver = getActivity().getContentResolver();
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME, "flausch-" + System.currentTimeMillis() + ".jpg");
            values.put(MediaStore.MediaColumns.MIME_TYPE, "image/jpeg");
            values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Flausch");
            Uri output;
            try {
                output = resolver.insert(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
                        values);
                if (output == null) {
                    throw new IOException("cannot create a MediaStore entry");
                }
                try (OutputStream out = new FileOutputStream(new File(getActivity().getFilesDir(), CAMERA_PENDING))) {
                    out.write(output.toString().getBytes("UTF-8"));
                }
            } catch (Exception e) {
                remove();
                onDocumentDone(STATUS_FAILED, e.toString());
                return null;
            }
            getArguments().putString(ARG_OUTPUT, output.toString());
            Intent intent = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
            intent.putExtra(MediaStore.EXTRA_OUTPUT, output);
            intent.setClipData(ClipData.newRawUri("", output));
            intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_READ_URI_PERMISSION);
            return intent;
        }

        private void deleteCameraEntry() {
            String output = getArguments().getString(ARG_OUTPUT);
            if (output != null) {
                deleteCameraEntry(getActivity().getContentResolver(), getActivity().getFilesDir(), Uri.parse(output));
            }
        }

        static void deleteCameraEntry(ContentResolver resolver, File filesDir, Uri output) {
            try {
                resolver.delete(output, null, null);
            } catch (Exception e) {
                Log.w("flausch", "cannot delete the camera entry", e);
            }
            new File(filesDir, CAMERA_PENDING).delete();
        }

        @Override
        public void onActivityResult(int requestCode, int resultCode, Intent data) {
            if (requestCode != REQUEST_CODE) {
                return;
            }
            final Bundle args = getArguments();
            final int mode = args.getInt(ARG_MODE);
            final String output = args.getString(ARG_OUTPUT);
            final boolean ok = resultCode == Activity.RESULT_OK;
            final Uri uri = mode == MODE_CAMERA ? (ok && output != null ? Uri.parse(output) : null)
                    : (ok && data != null ? data.getData() : null);
            final ContentResolver resolver = getActivity().getContentResolver();
            final File filesDir = getActivity().getFilesDir();
            final String path = args.getString(ARG_PATH);
            remove();
            if (uri == null) {
                if (mode == MODE_CAMERA && output != null) {
                    deleteCameraEntry(resolver, filesDir, Uri.parse(output));
                }
                onDocumentDone(STATUS_CANCELLED, null);
                return;
            }
            new Thread(new Runnable() {
                @Override
                public void run() {
                    if (mode == MODE_OPEN || mode == MODE_SAVE) {
                        // PDFs are smaller than backups (which can hold many photos).
                        copyDocument(resolver, uri, path, mode == MODE_SAVE,
                                args.getString(ARG_MIME).contains("pdf") ? MAX_DOCUMENT_BYTES : MAX_BACKUP_BYTES);
                        return;
                    }
                    String title = mode == MODE_CAMERA ? "camera" : displayName(resolver, uri);
                    String error = null;
                    try {
                        writePhoto(resolver, uri, path);
                    } catch (Exception e) {
                        error = e.toString();
                    }
                    if (mode == MODE_CAMERA) {
                        deleteCameraEntry(resolver, filesDir, uri);
                    }
                    if (error == null) {
                        onDocumentDone(STATUS_OK, title);
                    } else {
                        onDocumentDone(STATUS_FAILED, error);
                    }
                }
            }).start();
        }

        private void remove() {
            getFragmentManager().beginTransaction().remove(this).commitAllowingStateLoss();
        }
    }
}
