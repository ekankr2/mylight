# MyLight

**Your fans and graphics card, one color, one tiny app.**

A single exe under 400 KB, written in Rust, that finds your Gigabyte motherboard and ZOTAC graphics card and lights them together. About 3 MB of private memory in the tray. No installer. No kernel driver. No account.

![MyLight window](docs/screenshot.png)

[한국어 설명](#한국어)

## Why

- **Finds your parts by itself.** Unknown hardware is left alone: no guessing, no commands sent.
- **Colors that match.** LEDs turn soft pinks purple and pastels white. MyLight corrects for that, separately for fans and graphics card.
- **Quiet in the background.** Effects run on the lighting chips themselves, so nothing is streamed while you play.
- **Easy on your card.** ZOTAC cards save every change to flash, so MyLight only writes when something really changed.

Static, breathing, color cycle, rainbow (on boards that have it) and off. Presets, tray icon, start with Windows, and your colors are sent again after sleep. In English, Korean and Chinese.

## Supported hardware

| | Tested | Experimental |
|---|---|---|
| **Gigabyte boards** with the IT5711 chip | B850M AORUS ELITE WIFI6E ICE | 156 more, listed in [board_table.rs](src/board_table.rs) |
| **ZOTAC cards** | RTX 5070 SOLID | RTX 4060 Ti Twin Edge 8G, 4070 Twin Edge, 4070 Super Trinity / Twin Edge, 4070 Ti Super Trinity, 4080 Super Trinity |

*Experimental* means the details come from OpenRGB, but nobody has tried them with MyLight yet. **Have one of these?** Click **Diagnostics**, paste the text into an issue, and say whether it works. The text contains part names and lighting settings, no serial numbers or user names.

RAM is not supported. Need more hardware? Use [OpenRGB](https://openrgb.org), which supports far more devices.

## Use

1. Turn off **Settings > Personalization > Dynamic Lighting** in Windows. Otherwise Windows overrides the motherboard.
2. Close other lighting apps (Gigabyte Control Center lighting, ZOTAC FireStorm, OpenRGB).
3. Put `MyLight.exe` in a folder of its own and run it. Settings are saved next to it.

On first launch nothing changes until you pick a color. The exe is not signed, so Windows may show a warning.

**Only part of a fan lights up?** Raise *LEDs/header*.
**Which header is which fan?** Untick *Same for everything* and give each header its own color.

## Build

Install [Rust](https://rustup.rs), then:

```
cargo build --release
```

The result is `target/release/MyLight.exe`. `cargo test` checks the commands without touching any hardware, and `cargo run --features demo` opens the window without sending any lighting commands.

All texts are in [lang.rs](src/lang.rs). Corrections and new languages are welcome.

## Credits and license

Device protocols and board data come from [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), including Peter Berendi's [ZOTAC work](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/2625). MyLight is a separate project and is not affiliated with OpenRGB, Gigabyte or ZOTAC.

Licensed under [GPL-2.0-only](LICENSE). This software sends commands directly to hardware and comes with no warranty. Use it at your own risk.

---

## 한국어

**팬과 그래픽카드를 한 가지 색으로, 작은 앱 하나로.**

기가바이트 메인보드와 조텍 그래픽카드를 자동으로 인식해 조명을 함께 맞추는 앱입니다. Rust로 만든 400KB 미만의 exe 하나이고, 트레이에서 메모리를 약 3MB(전용 메모리 기준) 씁니다. 설치도, 커널 드라이버도 필요 없습니다. 모르는 부품에는 명령을 보내지 않습니다.

1. Windows **설정 > 개인 설정 > 동적 조명**을 끄세요. 켜져 있으면 메인보드 색을 Windows가 덮어씁니다.
2. GCC 조명, FireStorm, OpenRGB 같은 다른 조명 앱을 끄세요.
3. `MyLight.exe`를 전용 폴더에 두고 실행하세요. 오른쪽 아래 메뉴에서 한국어로 바꿀 수 있습니다.

실제로 확인한 부품은 B850M AORUS ELITE WIFI6E ICE와 ZOTAC RTX 5070 SOLID입니다. 나머지는 실험적 지원이니, **진단 정보** 버튼으로 복사한 내용과 함께 결과를 이슈에 남겨주세요. 램은 지원하지 않습니다.
