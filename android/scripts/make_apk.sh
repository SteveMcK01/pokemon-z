#!/usr/bin/env bash
set -euo pipefail
engine=${1:?native library} out=${2:?output APK} keystore=${3:?test keystore}
repo_root=${REPO_ROOT:-/src}
adrenotools_dir=${ADRENOTOOLS_DIR:-/work/adrenotools}
package_name=${PACKAGE_NAME:-io.github.stevemck01.pokemonz}

app="$repo_root/android/app"
manifest_src="$app/src/main/AndroidManifest.xml"
java="$app/src/main/java"
[[ -f "$manifest_src" ]] || { manifest_src="$app/AndroidManifest.xml"; java="$app/java"; }
test -f "$manifest_src"
test -d "$java"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex" "$work/lib/arm64-v8a" "$work/assets"

cp "$manifest_src" "$work/AndroidManifest.xml"
if [[ -n "${VERSION_CODE:-}" ]]; then
    sed -i -E "s/android:versionCode=\"[^\"]*\"/android:versionCode=\"${VERSION_CODE}\"/" "$work/AndroidManifest.xml"
fi
if [[ -n "${VERSION_NAME:-}" ]]; then
    sed -i -E "s/android:versionName=\"[^\"]*\"/android:versionName=\"${VERSION_NAME}\"/" "$work/AndroidManifest.xml"
fi

cp -r "$app/src/main/assets/." "$work/assets/"
if [[ -n "${LLVM_ZIP:-}" ]]; then
    test -f "$LLVM_ZIP"
    mkdir -p "$work/llvm_unpack" "$work/assets/llvm-include" "$work/assets/licenses"
    unzip -q "$LLVM_ZIP" -d "$work/llvm_unpack"
    test -f "$work/llvm_unpack/bin/llvm"
    cp "$work/llvm_unpack/bin/llvm" "$work/lib/arm64-v8a/libzakuro_llvm.so"
    chmod 0755 "$work/lib/arm64-v8a/libzakuro_llvm.so"
    cp "$work/llvm_unpack/include/"* "$work/assets/llvm-include/"
    for lic in "$work/llvm_unpack"/LICENSE-*.txt; do
        [[ -f "$lic" ]] && cp "$lic" "$work/assets/licenses/"
    done
fi

"$BUILD_TOOLS_BIN/aapt2" compile --dir "$app/src/main/res" -o "$work/resources.zip"
"$BUILD_TOOLS_BIN/aapt2" link -o "$work/unsigned.apk" --manifest "$work/AndroidManifest.xml" -I "$ANDROID_JAR" -A "$work/assets" "$work/resources.zip"
mapfile -t sources < <(find "$java" -name '*.java' | LC_ALL=C sort)
((${#sources[@]} > 0))
javac -nowarn -encoding UTF-8 --release 11 -classpath "$ANDROID_JAR" -d "$work/classes" "${sources[@]}"
mapfile -t classes < <(find "$work/classes" -name '*.class' | LC_ALL=C sort)
"$BUILD_TOOLS_BIN/d8" --min-api 30 --lib "$ANDROID_JAR" --output "$work/dex" "${classes[@]}"
cp "$engine" "$work/lib/arm64-v8a/libzakuro_android.so"
for library in libadrenotools.so libhook_impl.so libmain_hook.so libfile_redirect_hook.so libgsl_alloc_hook.so; do
    mapfile -t found < <(find "$adrenotools_dir" -type f -name "$library")
    ((${#found[@]} == 1))
    "$NDK_BIN/llvm-strip" -o "$work/lib/arm64-v8a/$library" "${found[0]}"
done
(cd "$work/dex" && zip -q "$work/unsigned.apk" classes.dex)
(cd "$work" && zip -q -r -0 unsigned.apk lib)
"$BUILD_TOOLS_BIN/zipalign" -P 16 -f 4 "$work/unsigned.apk" "$work/aligned.apk"
umask 077
export ZAKURO_KEYSTORE_PASSWORD=${ZAKURO_KEYSTORE_PASSWORD:-android}
export ZAKURO_KEY_PASSWORD=${ZAKURO_KEY_PASSWORD:-$ZAKURO_KEYSTORE_PASSWORD}
key_alias=${ZAKURO_KEY_ALIAS-zakuro-android-test}
if [[ ! -f "$keystore" ]]; then
    keytool -genkeypair -storetype PKCS12 -keystore "$keystore" -storepass:env ZAKURO_KEYSTORE_PASSWORD \
        -keypass:env ZAKURO_KEY_PASSWORD -alias zakuro-android-test -keyalg RSA -keysize 4096 \
        -validity 10000 -dname 'CN=Pokemon Z Android Test'
fi
"$BUILD_TOOLS_BIN/apksigner" sign --ks "$keystore" --ks-pass env:ZAKURO_KEYSTORE_PASSWORD \
    --key-pass env:ZAKURO_KEY_PASSWORD \
    ${key_alias:+--ks-key-alias "$key_alias"} ${ZAKURO_LINEAGE:+--lineage "$ZAKURO_LINEAGE" --rotation-min-sdk-version 28 --v1-signing-enabled false --v2-signing-enabled false} \
    --out "$out" "$work/aligned.apk"
"$BUILD_TOOLS_BIN/apksigner" verify --verbose --print-certs "$out"
"$BUILD_TOOLS_BIN/zipalign" -c -P 16 4 "$out"
"$BUILD_TOOLS_BIN/aapt" dump badging "$out" > "$work/badging"
grep -q "package: name='$package_name'" "$work/badging"
grep -q "launchable-activity: name='io.github.zakuro.android.Launcher'" "$work/badging"
unzip -Z1 "$out" > "$work/entries"
grep -qx 'lib/arm64-v8a/libzakuro_android.so' "$work/entries"
if [[ -n "${LLVM_ZIP:-}" ]]; then
    grep -qx 'lib/arm64-v8a/libzakuro_llvm.so' "$work/entries"
fi
if grep '^assets/' "$work/entries" | grep -Ev '^assets/(licenses/[^/]+\.txt|llvm-include/[^/]+|fonts/[^/]+\.ttf)$'; then
    echo 'Unexpected bundled assets' >&2; exit 1
fi
for library in libadrenotools.so libhook_impl.so libmain_hook.so libfile_redirect_hook.so libgsl_alloc_hook.so; do
    grep -qx "lib/arm64-v8a/$library" "$work/entries"
done
