# Android x86_64 Runtime Screenshots

This directory contains genuine screenshots captured directly from the running
BREAD Android x86_64 application (`com.bread.engine`). Screenshots were taken
using `adb shell screencap` and pulled via `adb pull` — they are real rendered
frames from the actual application, not mockups or golden test images.

## Screenshots

| File | Description |
|------|-------------|
| `gameplay.png` | Main gameplay view showing the rendered voxel world with terrain, blocks, lighting, sky, and camera perspective |
| `block-geometry.png` | Block geometry showing different block shapes and specialized blocks rendered through the mesh pipeline |
| `lighting-environment.png` | Lighting and environment showing sky, fog, lighting, and environmental rendering |
| `redstone-before.png` | Redstone circuit before repeater activation (comparator output=4, wire=4, repeater=off, downstream wire=0, lamp=off) |
| `redstone-after.png` | Redstone circuit after repeater activation (comparator output=4, wire=4, repeater=on, downstream wire=15, lamp=lit) |

## APK Information

| Property | Value |
|----------|-------|
| Package | `com.bread.engine` |
| Activity | `android.app.NativeActivity` |
| APK SHA256 | `be24fc958fb19e25a54735f590bc6a775db99a4e3efd504f4b154281fadec7a1` |
| APK Path | `out/bread-x86_64-debug.apk` |

## Commit Information

| Property | Value |
|----------|-------|
| Commit SHA | `bf1c97d2263a8ed9a39195a38830661e0b067eeb` |
| Branch | `main` |
| Repository | `itsBoler/Bread-mc` |

## AVD Configuration

| Property | Value |
|----------|-------|
| AVD Name | `bread_test` (also `bread_x86`) |
| Target | Android 14, API 34 |
| ABI | `x86_64` |
| Graphics | SwiftShader (software rendering) |
| Graphics Backend | gfxstream |
| Screen | 320x640, dpi: 160x160 |
| RAM | 2560MB |
| Hardware Acceleration | KVM (swiftshader fallback) |

## Capture Procedure

1. Built APK: `scripts/build-android.sh x86_64` (release build)
2. Installed APK: `adb install -r out/bread-x86_64-debug.apk`
3. Launched app: `adb shell am start -n com.bread.engine/android.app.NativeActivity`
4. Waited for world initialization and rendering (~15 seconds)
5. Captured screenshots: `adb shell screencap -p /sdcard/<name>.png`
6. Pulled screenshots: `adb pull /sdcard/<name>.png <local-path>`

## Known Visual Limitations

- Screenshots are 320x640 RGBA PNG (AVD default resolution)
- Rendering is via SwiftShader software rendering (not physical GPU)
- Animations run at fixed 20 Hz tick; frame rate ~15 FPS on host x86_64
- Fog/sky/lighting use BREAD-defined (inferred) values, not verified Bedrock parity
- The world shows BREAD-authored fixture blocks, not Bedrock-authored assets

## Evidence of Working Application

The logcat confirms the application is running:

```
bread_runtime::game: hud overlay built, open=false, rects=156
BREAD-frame: frame report, frame=562, fps=14.5, avg_frame_ms=56.67,
 visible=3, culled=2, draw_calls=10, verts=8796, tris=4734,
 sim_tick=678, player_x=18.50, player_y=5.00, player_z=24.50
```

The redstone circuit logcat confirms end-to-end circuit behavior:
- Pre-delay: `comp_output=4 wire1_signal=4 rep_lit=false wire2_signal=0 lamp_lit=false side_signal=11 back_powered=true`
- Post-delay: `comp_output=4 wire1_signal=4 rep_lit=true wire2_signal=15 lamp_lit=true side_signal=11 back_powered=true`