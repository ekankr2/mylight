# MyLight

**Your fans and graphics card, one color, one tiny app.**

A single exe under 500 KB, written in Rust, that finds your motherboard and NVIDIA graphics card and lights them together, whoever made them. About 3 MB of private memory in the tray. No installer. No kernel driver. No account.

![MyLight window](docs/screenshot.png)

[Website and download](https://eklab.kr/software/mylight/en/) | [한국어 설명](#한국어)

## Why

- **Finds your parts by itself.** Unknown hardware is left alone: no guessing, no commands sent.
- **Colors that match.** LEDs turn soft pinks purple and pastels white. MyLight corrects for that, separately for fans and graphics card.
- **Quiet in the background.** Effects run on the lighting chips themselves, so nothing is streamed while you play.
- **Easy on your hardware.** Nothing is stored permanently on boards or cards. ZOTAC cards do that by themselves on every change, so MyLight only writes when something really changed.

Static, breathing, color cycle, rainbow (on boards that have it) and off. Presets, tray icon, start with Windows, and your colors are sent again after sleep. In English, Korean and Chinese.

## Supported hardware

| | Tested | Experimental |
|---|---|---|
| **Gigabyte boards** with the IT5711 chip | B850M AORUS ELITE WIFI6E ICE | 156 more, listed in [board_table.rs](src/board_table.rs) |
| **ASUS boards** with Aura USB | | Any board with this chip |
| **ASRock boards** with Polychrome USB | | Any board with this chip |
| **MSI boards** with Mystic Light (185-byte version) | | 95 boards, listed by USB id in [msi.rs](src/msi.rs) |
| **NVIDIA cards** | ZOTAC RTX 5070 SOLID | About 500 from ASUS, MSI, Gigabyte, ZOTAC, Palit, Gainward, Colorful and PNY, listed in [gpu_table.rs](src/gpu_table.rs) |

*Experimental* means the details come from OpenRGB, but nobody has tried them with MyLight yet. **Have one of these?** Choose **Settings > Diagnostics**, paste the text into an issue, and say whether it works. The text contains part names and lighting settings, no serial numbers or user names.

A board or card works on its own; you do not need both. On ASUS and ASRock boards all fan headers share one color, and graphics cards show a color cycle instead of a rainbow.

**Not supported:** AMD and Intel cards, RAM, older boards without a USB lighting chip, and the newest MSI boards (X870 and similar), which use a different format. Need more hardware? Use [OpenRGB](https://openrgb.org), which supports far more devices.

## Use

1. Turn off **Settings > Personalization > Dynamic Lighting** in Windows. Otherwise Windows overrides the motherboard.
2. Close other lighting apps (Gigabyte Control Center lighting, Armoury Crate, MSI Center, Polychrome Sync, ZOTAC FireStorm, OpenRGB).
3. Put `MyLight.exe` in a folder of its own and run it. Settings are saved next to it.

On first launch nothing changes until you pick a color. The exe is not signed, so Windows may show a warning.

**Only part of a fan lights up?** Raise the LEDs per fan header under *Settings* (Gigabyte boards).
**Which header is which fan?** Untick *Same for everything* and give each header its own color.

## Build

Install [Rust](https://rustup.rs), then:

```
cargo build --release
```

The result is `target/release/MyLight.exe`. `cargo test` checks the commands without touching any hardware, and `cargo run --features demo` opens the window without sending any lighting commands.

All texts are in [lang.rs](src/lang.rs). Corrections and new languages are welcome.

## Credits and license

Device protocols, board data and card ids come from [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), including Peter Berendi's [ZOTAC work](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/2625). MyLight is a separate project and is not affiliated with OpenRGB or any hardware maker.

Licensed under [GPL-2.0-only](LICENSE). This software sends commands directly to hardware and comes with no warranty. Use it at your own risk.

---

## 한국어

**팬과 그래픽카드를 한 가지 색으로, 작은 앱 하나로.** 받는 곳은 [eklab.kr/software/mylight](https://eklab.kr/software/mylight/)입니다.

메인보드와 엔비디아 그래픽카드를 자동으로 인식해 조명을 함께 맞추는 앱입니다. Rust로 만든 500KB 미만의 exe 하나이고, 트레이에서 메모리를 약 3MB(전용 메모리 기준) 씁니다. 설치도, 커널 드라이버도 필요 없습니다. 모르는 부품에는 명령을 보내지 않습니다.

1. Windows **설정 > 개인 설정 > 동적 조명**을 끄세요. 켜 두시면 MyLight로 고른 색이 메인보드에 남지 않습니다.
2. GCC 조명, Armoury Crate, MSI Center, FireStorm, OpenRGB 같은 다른 조명 앱을 끄세요.
3. `MyLight.exe`를 전용 폴더에 두고 실행하세요. 한국어 윈도우에서는 처음부터 한국어로 켜지고, 언어는 **설정**에서 바꿉니다.

지원 부품입니다. 보드나 그래픽카드 중 하나만 있어도 됩니다.

- **메인보드**: 기가바이트(IT5711 칩 157종), 에이수스(Aura USB), 애즈락(Polychrome USB), MSI(95종)
- **그래픽카드**: 에이수스, MSI, 기가바이트, 조텍, 팔릿, 게인워드, 컬러풀, PNY의 엔비디아 카드 약 500종
- **미지원**: AMD·인텔 그래픽카드, 램, USB 조명 칩이 없는 구형 보드, X870 같은 최신 MSI 보드

실제로 확인한 부품은 B850M AORUS ELITE WIFI6E ICE와 ZOTAC RTX 5070 SOLID입니다. 나머지는 실험적 지원이니, **설정 > 진단 정보**로 복사한 내용과 함께 결과를 이슈에 남겨주세요.
