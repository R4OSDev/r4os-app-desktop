//! Shell hit targets and the seven controls of every live window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum WindowPart { Body, Close, Minimize, Maximize, Restore, Info, Taskbar }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target(usize);
#[allow(non_upper_case_globals)]
impl Target {
    const WINDOW_BASE: usize = 256;
    const PARTS: usize = 7;
    pub const fn raw(self) -> usize { self.0 }
    pub const fn window(index: usize, part: WindowPart) -> Self {
        Self(Self::WINDOW_BASE + index * Self::PARTS + part as usize)
    }
    pub fn window_index(self) -> Option<usize> {
        self.0.checked_sub(Self::WINDOW_BASE).map(|offset| offset / Self::PARTS)
    }
    pub fn is_taskbar_window(self) -> bool {
        self.window_index().is_some_and(|i| self == Self::window(i, WindowPart::Taskbar))
    }
    pub const TaskbarPrevious: Self = Self(182);
    pub const TaskbarNext: Self = Self(183);
    pub const None: Self = Self(0);
    pub const MenuTerminal: Self = Self(1);
    pub const MenuNotepad: Self = Self(2);
    pub const MenuSynth: Self = Self(3);
    pub const MenuRun: Self = Self(4);
    pub const MenuSettings: Self = Self(5);
    pub const MenuHalt: Self = Self(7);
    pub const MenuRestart: Self = Self(8);
    pub const MenuPoweroff: Self = Self(9);
    pub const MenuTerminalMode: Self = Self(10);
    pub const MenuDevmgr: Self = Self(11);
    pub const MenuSettingsAppearance: Self = Self(12);
    pub const MenuSettingsNetwork: Self = Self(14);
    pub const MenuSettingsTime: Self = Self(15);
    pub const MenuPaint: Self = Self(16);
    pub const MenuCalc: Self = Self(17);
    pub const MenuSettingsDefaultApps: Self = Self(18);
    pub const MenuSettingsServices: Self = Self(19);
    pub const MenuSettingsRegistry: Self = Self(20);
    pub const MenuSettingsLogCenter: Self = Self(21);
    pub const MenuR4code: Self = Self(22);
    pub const MenuPrograms: Self = Self(23);
    pub const MenuProgramsInternet: Self = Self(24);
    pub const MenuKlickifax: Self = Self(25);
    pub const MenuUpdate: Self = Self(26);
    pub const MenuSettingsDisplay: Self = Self(27);
    pub const MenuScreenOff: Self = Self(28);
    pub const MenuSpectra: Self = Self(29);
    pub const MenuPortex: Self = Self(30);
    pub const MenuShutDown: Self = Self(31);
    pub const StartMenuPanel: Self = Self(50);
    pub const StartMenuBackdrop: Self = Self(51);
    pub const RunClose: Self = Self(60);
    pub const RunOk: Self = Self(61);
    pub const RunCancel: Self = Self(62);
    pub const MessageClose: Self = Self(63);
    pub const MessageOk: Self = Self(64);
    pub const RunBackdrop: Self = Self(67);
    pub const MessageBackdrop: Self = Self(68);
    pub const RunBrowse: Self = Self(69);
    pub const RunInput: Self = Self(70);
    pub const MessageYes: Self = Self(71);
    pub const MessageNo: Self = Self(72);
    pub const SettingsOk: Self = Self(73);
    pub const SettingsCancel: Self = Self(74);
    #[cfg(test)]
    pub const WmClose: Self = Self::window(1, WindowPart::Close);
    #[cfg(test)]
    pub const TerminalClose: Self = Self::window(0, WindowPart::Close);
    #[cfg(test)]
    pub const WmMin: Self = Self::window(1, WindowPart::Minimize);
    #[cfg(test)]
    pub const TerminalMin: Self = Self::window(0, WindowPart::Minimize);
    #[cfg(test)]
    pub const WmMaxNormal: Self = Self::window(1, WindowPart::Maximize);
    #[cfg(test)]
    pub const TerminalMaxNormal: Self = Self::window(0, WindowPart::Maximize);
    #[cfg(test)]
    pub const WmMaxFull: Self = Self::window(1, WindowPart::Restore);
    #[cfg(test)]
    pub const TerminalMaxFull: Self = Self::window(0, WindowPart::Restore);
    #[cfg(test)]
    pub const App2Close: Self = Self::window(2, WindowPart::Close);
    #[cfg(test)]
    pub const App2Min: Self = Self::window(2, WindowPart::Minimize);
    #[cfg(test)]
    pub const App2MaxNormal: Self = Self::window(2, WindowPart::Maximize);
    #[cfg(test)]
    pub const App2MaxFull: Self = Self::window(2, WindowPart::Restore);
    #[cfg(test)]
    pub const App3Close: Self = Self::window(3, WindowPart::Close);
    #[cfg(test)]
    pub const App3Min: Self = Self::window(3, WindowPart::Minimize);
    #[cfg(test)]
    pub const App3MaxNormal: Self = Self::window(3, WindowPart::Maximize);
    #[cfg(test)]
    pub const App3MaxFull: Self = Self::window(3, WindowPart::Restore);
    #[cfg(test)]
    pub const TerminalInfo: Self = Self::window(0, WindowPart::Info);
    #[cfg(test)]
    pub const WmInfo: Self = Self::window(1, WindowPart::Info);
    #[cfg(test)]
    pub const App2Info: Self = Self::window(2, WindowPart::Info);
    #[cfg(test)]
    pub const App3Info: Self = Self::window(3, WindowPart::Info);
    #[cfg(test)]
    pub const TerminalWindow: Self = Self::window(0, WindowPart::Body);
    #[cfg(test)]
    pub const WmWindow: Self = Self::window(1, WindowPart::Body);
    #[cfg(test)]
    pub const App2Window: Self = Self::window(2, WindowPart::Body);
    #[cfg(test)]
    pub const App3Window: Self = Self::window(3, WindowPart::Body);
    #[cfg(test)]
    pub const TerminalTaskbar: Self = Self::window(0, WindowPart::Taskbar);
    #[cfg(test)]
    pub const WmTaskbar: Self = Self::window(1, WindowPart::Taskbar);
    #[cfg(test)]
    pub const App2Taskbar: Self = Self::window(2, WindowPart::Taskbar);
    #[cfg(test)]
    pub const App3Taskbar: Self = Self::window(3, WindowPart::Taskbar);
    pub const VolumePopupBackdrop: Self = Self(124);
    pub const VolumePopupSlider: Self = Self(125);
    pub const VolumePopupMute: Self = Self(126);
    pub const VolumeOutput0: Self = Self(127);
    pub const VolumeOutput1: Self = Self(128);
    pub const VolumeOutput2: Self = Self(129);
    pub const VolumeOutput3: Self = Self(130);
    pub const VolumeOutputAuto: Self = Self(131);
    pub const VolumeOutputPrevious: Self = Self(132);
    pub const VolumeOutputNext: Self = Self(133);
    pub const VolumePopupSurface: Self = Self(134);
    pub const StartButton: Self = Self(140);
    pub const TaskbarKeyboardLayout: Self = Self(141);
    pub const TimeMenuClock: Self = Self(142);
    pub const TimeMenuSettings: Self = Self(143);
    pub const TaskbarClock: Self = Self(144);
    pub const TimeMenuBackdrop: Self = Self(145);
    pub const QuickShowDesktop: Self = Self(146);
    pub const QuickComputer: Self = Self(147);
    pub const TaskbarVolume: Self = Self(148);
    pub const TaskbarTrayExternal: Self = Self(149);
    pub const DesktopIcon1: Self = Self(150);
    pub const DesktopIcon2: Self = Self(151);
    pub const DesktopIcon3: Self = Self(152);
    pub const DesktopIcon4: Self = Self(153);
    pub const DesktopIcon5: Self = Self(154);
    pub const DesktopIcon6: Self = Self(155);
    pub const DesktopIcon7: Self = Self(156);
    pub const DesktopIcon8: Self = Self(157);
    pub const DesktopItem9: Self = Self(158);
    pub const DesktopItem10: Self = Self(159);
    pub const DesktopItem11: Self = Self(160);
    pub const DesktopItem12: Self = Self(161);
    pub const DesktopItem13: Self = Self(162);
    pub const DesktopItem14: Self = Self(163);
    pub const DesktopItem15: Self = Self(164);
    pub const DesktopItem16: Self = Self(165);
    pub const DesktopItem17: Self = Self(166);
    pub const DesktopItem18: Self = Self(167);
    pub const DesktopItem19: Self = Self(168);
    pub const DesktopItem20: Self = Self(169);
    pub const DesktopItem21: Self = Self(170);
    pub const DesktopItem22: Self = Self(171);
    pub const DesktopItem23: Self = Self(172);
    pub const DesktopItem24: Self = Self(173);
    pub const DesktopItem25: Self = Self(174);
    pub const DesktopItem26: Self = Self(175);
    pub const DesktopItem27: Self = Self(176);
    pub const DesktopItem28: Self = Self(177);
    pub const DesktopItem29: Self = Self(178);
    pub const DesktopItem30: Self = Self(179);
    pub const DesktopItem31: Self = Self(180);
    pub const DesktopItem32: Self = Self(181);
}
