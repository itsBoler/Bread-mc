# Minecraft Bedrock APK — Feasibility Analysis (2026-11-14)

**Verdict: BLOCKED. Minecraft cannot be run on this Codespace, on technical and provenance grounds.**

## 1. What files exist

Only one relevant file found in the repository:

| File | Size | SHA-256 | mtime |
|---|---|---|---|
| `android-testing/tests/testdata/minecraft-26-60.apk` | 378,816,625 bytes | `3a89ec951b73c62d07de810ca529b0c4f1ebebd42b05b64a4d20c545834ea0ac` | 2026-10-27 (embedded) / 2026-11-14 (local) |

No `.apks`, `.aab`, `.xapk`, or `.obb` files anywhere. Single universal APK, no splits, no expansion files.

## 2. APK identification (`aapt2 dump badging`)

- Package: `com.mojang.minecraftpe`
- versionName: **1.26.60.4**, versionCode: 972606004
- minSdk: **32** (Android 12), targetSdk: **36** (Android 16), compileSdk 36
- OpenGL ES required: `0x20000` (ES 2.0)
- Landscape orientation
- `install-location`: `preferExternal`
- native-code: **`arm64-v8a` ONLY** — no x86, no x86_64, no other ABI

Native libraries (all `lib/arm64-v8a/`):

```
libminecraftpe.so        342,231,392 B  (game core)
libfmod.so                 1,517,320 B  (audio)
libmaesdk.so               7,338,096 B  (Mojang SDK/FIB)
libMediaDecoders_Android.so 1,517,320 B
libPlayFabMultiplayer.so   4,307,040 B
libconscrypt_jni.so        2,103,592 B
libpairipcore.so             656,448 B  (Google Play Integrity / Pairip)
libmcfix.so                  161,640 B
libHttpClient.Android.so     335,976 B
libc++_shared.so           1,253,544 B
```

Permissions of interest: `INTERNET`, `com.android.vending.CHECK_LICENSE`,
`com.android.vending.BILLING`, `com.google.android.c2dm.permission.RECEIVE`,
`android.permission.POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `WAKE_LOCK`,
`RECEIVE_BOOT_COMPLETED`, `WRITE/READ_EXTERNAL_STORAGE`.

**Play license + integrity enforcement are present in the binary.**

## 3. APK authenticity — this is NOT an official Mojang/Microsoft build

`apksigner verify --verbose`:

```
Verified using v1 scheme: false
Verified using v3 scheme: true
Signer #1 certificate DN: CN=Debug, O=Android, C=US
Signer #1 SHA-256: 270bd2be7f603eff590cf64728c3b2b054416ac898022de08c7113f1eaa43e31
```

Every official Android release ships with the developer's release key (Mojang/Microsoft — never
`CN=Debug`). A `CN=Debug` signer means the APK was decompiled/reassembled (or at minimum re-signed)
by someone other than Mojang. Without byte-level comparison to a known-good Play download, we cannot
determine **what** was modified. It must be treated as an untrusted, non-official build.

> The PRD says: "Never modify the original APK. Preserve its integrity." — preserved. This APK was
> **not** executed and will not be launched while its provenance is unknown.

## 4. Compatibility with the existing emulator (verified 2026-11-14)

Environment re-verified: 2× AMD EPYC 7763 vCPUs, 7.8 GB RAM (no swap), 32 GB overlay (13 GB free),
Ubuntu 24.04, `/dev/kvm` = AMD SVM / KVM 12 (opens OK after ACL), API 34 `default;x86_64` image,
SwiftShader GPU, Appium 3.9.0 + uiautomator2.

| Requirement | Status |
|---|---|
| Android API (min 32 ≤ 34) | ✅ compatible |
| OpenGL ES 2.0 (SwiftShader provides 3.x) | ✅ compatible |
| x86_64 → arm64-v8a native code | ❌ **NO_MATCHING_ABIS** — install attempted, failed as expected (`INSTALL_FAILED_NO_MATCHING_ABIS`) |
| KVM acceleration | x86-only (AMD-V); ARM64 guest cannot use it |
| Waydroid / Anbox (`/dev/binder`, `/dev/ashmem`) | ❌ absent |
| ARM translation layer (modern images) | ❌ not shipped for API 34 on x86_64 hosts |

Per the official Android documentation, ARM-based system images on Intel/AMD CPUs cannot use VM
acceleration. After the user's decision (2026-11-14) to use the APK anyway, one bounded test-only
attempt was made: `system-images;android-34;google_apis_playstore;arm64-v8a` (3.2 GB) was downloaded
and AVD `bread_mc_arm64` was created (pixel_5 profile, 3072 MB RAM, `-accel off`, TCG).

**Result — FATAL at emulator launch (verbatim):**

```
INFO  | Found systemPath .../system-images/android-34/google_apis_playstore/arm64-v8a/
FATAL | Avd's CPU Architecture 'arm64' is not supported by the QEMU2 emulator on x86_64 host.
         System image must match the host architecture.
```

Not an AVD, image or flag problem — the QEMU2 emulator on this x86_64 host refuses `arm64` guests
categorically. No ARM image can fix this. The attempt was discontinued, and the test-only image and
AVD were deleted afterwards (disk went 58% → 68% → 58% used). `bread_test` (x86_64, KVM) remains
untouched and is running.

**Install result on the working AVD:**
```
Failure [INSTALL_FAILED_NO_MATCHING_ABIS: Failed to extract native libraries, res=-113]
```
Minecraft was not installed. It has never run on this machine. Nothing was patched, bypassed or signed over.

## 5. Additional blockers beyond ABI

1. **Play licensing / Play Integrity (Pairip)** — `CHECK_LICENSE`, `BILLING` and `libpairipcore.so`
   are present. Neither the default AOSP image nor a sideload can satisfy Play Integrity without a
   licensed Google account on a Play-certified device. We must not bypass this.
2. **Provenance** — the signer is a debug cert, not Mojang's. Even a successful launch would be an
   unverified, possibly-modified client — an invalid "reference" for BREAD's behavioral tests, and a
   security risk (this 380 MB binary with INTERNET/BILLING/BOOT_COMPLETED was never executed here).
3. **Resources** — 7.8 GB RAM, no swap; Minecraft needs ~2.5 GB+ and SwiftShader for a full 3D engine.

## 6. Next viable options (in priority order)

1. **User's licensed ARM64 Android device** (phone/tablet) with wireless ADB (`adb tcpip` /
   `adb connect <ip>:5555`). The only route that runs the genuine licensed game at usable speed.
   The official install from the Play Store there includes everything needed; the APK in this repo
   is not required at all — and cannot run on this Codespace regardless of provenance.
2. **ARM64 cloud VM** (e.g. Oracle Ampere A1 free tier, AWS Graviton), with KVM-accelerated arm64
   AVD or Cuttlefish, on the user's own legally-obtained APK. Feasible but heavy; **caveat:** Play
   Integrity (`libpairipcore.so`) will very likely refuse the app on any unlicensed/uncertified
   environment — this must be tested and, if it blocks, respected.
3. **BREAD-only on this Codespace**: keep the KVM x86_64 emulator + `android-testing/` harness for
   BREAD's own engine tests; reference datasets are then captured on the user's device.

Do **not** retry other ARM system images here: one attempt already proved QEMU2 on x86_64 refuses
`arm64` guests outright. Do not attempt to bypass Play Integrity — it is the game's own licensing
decision.

## 7. What was NOT done / NO claim made

- Minecraft has not been launched, installed (after the expected failure), or played.
- No DRM/licensing/authentication step was attempted or bypassed.
- The APK was hashed and read with stock SDK tools only; it was not repacked, modified or decompiled.
- No reference screenshots or experiments exist; Phases 4–7 are blocked pending the blocker above.
- One arm64-AVD attempt was made and fatal-failed at QEMU2 launch; the image and AVD were then
  deleted. No other system images were attempted.
