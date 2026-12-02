#!/bin/sh
# cargo-apk 0.10 only finds platforms/android-<targetSdk>, but since API 37 sdkmanager installs minor
# platforms such as android-37.2. Link the API level to the pinned platform from android/sdk.env.
set -e
platforms="$ANDROID_HOME/platforms"
level="${ANDROID_PLATFORM#android-}"
link="android-${level%%.*}"
if [ "$link" != "$ANDROID_PLATFORM" ] && ! { [ -d "$platforms/$link" ] && [ ! -L "$platforms/$link" ]; }; then
    ln -sfn "$ANDROID_PLATFORM" "$platforms/$link"
fi
