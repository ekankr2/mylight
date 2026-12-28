// SPDX-License-Identifier: GPL-2.0-only
//! Every text the user sees, in three languages. To fix a translation, edit the table below.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// Code used in the settings file, name shown in the menu, font.
pub const LANGUAGES: [(&str, &str, &str); 3] = [
    ("en", "English", "Segoe UI"),
    ("ko", "한국어", "Malgun Gothic"),
    ("zh", "中文", "Microsoft YaHei UI"),
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn current() -> usize {
    CURRENT.load(Relaxed)
}

pub fn set(index: usize) {
    CURRENT.store(index.min(LANGUAGES.len() - 1), Relaxed);
}

pub fn set_code(code: &str) {
    if let Some(i) = LANGUAGES.iter().position(|l| l.0 == code) {
        set(i);
    }
}

/// Best match for the language Windows itself is shown in, for the first launch.
pub fn system() -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3FF {
        0x12 => "ko",
        0x04 => "zh",
        _ => "en",
    }
}

pub fn t(m: Msg) -> &'static str {
    TEXT[m as usize][current()]
}

/// Like `t`, with `{}` replaced.
pub fn tf(m: Msg, value: &str) -> String {
    t(m).replace("{}", value)
}

macro_rules! messages {
    ($($name:ident: $en:literal, $ko:literal, $zh:literal;)*) => {
        #[derive(Clone, Copy)]
        pub enum Msg { $($name),* }
        const TEXT: &[[&str; 3]] = &[$([$en, $ko, $zh]),*];
    };
}

messages! {
    Preset: "Preset", "프리셋", "预设";
    Save: "Save", "저장", "保存";
    Delete: "Delete", "삭제", "删除";
    Cancel: "Cancel", "취소", "取消";
    SameForAll: "Same for everything", "모두 같은 색으로", "全部相同";
    Everything: "Everything", "전체", "全部";
    FanHeader: "Fan header {}", "팬 헤더 {}", "风扇接口 {}";
    FanHeaders: "Fan headers", "팬 헤더", "风扇接口";
    Motherboard: "Motherboard", "메인보드", "主板";
    GraphicsCard: "Graphics card", "그래픽카드", "显卡";
    Static: "Static", "고정색", "常亮";
    Breathing: "Breathing", "숨쉬기", "呼吸";
    Cycle: "Color cycle", "색상 순환", "颜色循环";
    Rainbow: "Rainbow", "무지개", "彩虹";
    Off: "Off", "끄기", "关闭";
    Brightness: "Brightness", "밝기", "亮度";
    Speed: "Speed", "속도", "速度";
    OtherColor: "Other color…", "다른 색…", "其他颜色…";
    Options: "Settings", "설정", "设置";
    LedsPerHeader: "Up to {} LEDs per fan header", "팬 헤더당 LED {}개까지", "每个风扇接口最多 {} 个 LED";
    Autostart: "Start with Windows", "윈도우 켤 때 같이 실행", "开机自动启动";
    Diagnostics: "Diagnostics", "진단 정보", "诊断信息";
    Copied: "Copied to the clipboard.", "클립보드에 복사했습니다", "已复制到剪贴板。";
    PresetName: "Preset name", "프리셋 이름", "预设名称";
    MyLook: "My look", "내 조명", "我的灯光";
    ReplaceAsk: "Replace preset '{}'?", "'{}' 프리셋을 덮어쓸까요?", "要覆盖预设“{}”吗？";
    DeleteAsk: "Delete preset '{}'?", "'{}' 프리셋을 삭제할까요?", "要删除预设“{}”吗？";
    Open: "Open", "열기", "打开";
    Exit: "Exit", "종료", "退出";
    Looking: "Looking for devices…", "장치를 찾는 중…", "正在查找设备…";
    NothingFound: "No supported parts found", "지원하는 부품을 찾지 못했습니다", "未找到支持的硬件";
    NothingSent: "MyLight sends nothing to your lights.", "조명에는 아무 명령도 보내지 않습니다", "不会向灯光发送任何命令。";
    Connected: "connected", "연결됨", "已连接";
    Experimental: "connected (experimental)", "연결됨 (시험 지원)", "已连接（实验性）";
    ChipMissing: "lighting chip not found", "조명 칩을 찾지 못했습니다", "未找到灯光芯片";
    ChipSilent: "lighting chip is not responding", "조명 칩이 응답하지 않습니다", "灯光芯片无响应";
    ChipLocked: "cannot open lighting chip", "조명 칩을 열지 못했습니다", "无法打开灯光芯片";
    ChipUnknown: "unknown lighting chip", "확인되지 않은 조명 칩입니다", "未知的灯光芯片";
    CommandFailed: "command failed", "명령 전송 실패", "命令发送失败";
    DriverMissing: "cannot load the NVIDIA driver", "NVIDIA 드라이버를 불러오지 못했습니다", "无法加载 NVIDIA 驱动";
    CardMissing: "graphics card not found", "그래픽카드를 찾지 못했습니다", "未找到显卡";
    SaveFailed: "Could not save settings: {}", "설정을 저장하지 못했습니다: {}", "无法保存设置：{}";
    AutostartFailed: "Could not change autostart.", "자동 실행을 바꾸지 못했습니다", "无法更改自动启动。";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_complete() {
        for row in TEXT {
            for s in row {
                assert!(!s.is_empty());
                assert_eq!(s.contains("{}"), row[0].contains("{}"), "{s}");
            }
        }
    }
}
