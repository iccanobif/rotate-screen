#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("This CLI only works on Windows.");
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    app::run()
}

#[cfg(target_os = "windows")]
mod app {
    use anyhow::{bail, Context, Result};
    use std::env;
    use std::ffi::OsStr;
    use std::io::{self, Write};
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Graphics::Gdi::{
        ChangeDisplaySettingsExW, EnumDisplayDevicesW, EnumDisplaySettingsExW, DEVMODEW,
        DISPLAY_DEVICEW, CDS_TEST, CDS_UPDATEREGISTRY, DISP_CHANGE_BADDUALVIEW,
        DISP_CHANGE_BADFLAGS, DISP_CHANGE_BADMODE, DISP_CHANGE_BADPARAM, DISP_CHANGE_FAILED,
        DISP_CHANGE_NOTUPDATED, DISP_CHANGE_RESTART, DISP_CHANGE_SUCCESSFUL,
        DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_MIRRORING_DRIVER,
        DISPLAY_DEVICE_PRIMARY_DEVICE, DM_DISPLAYORIENTATION, DM_PELSHEIGHT, DM_PELSWIDTH,
        DMDO_180, DMDO_270, DMDO_90, DMDO_DEFAULT, ENUM_CURRENT_SETTINGS,
    };

    #[derive(Clone, Debug)]
    struct DisplayInfo {
        device_name: String,
        adapter_name: String,
        monitor_name: String,
        width: u32,
        height: u32,
        rotation: Rotation,
        is_primary: bool,
    }

    impl DisplayInfo {
        fn summary(&self) -> String {
            let primary = if self.is_primary { " [primary]" } else { "" };
            format!(
                "{} — {}x{}, {}{}",
                self.display_name(),
                self.width,
                self.height,
                self.rotation.label(),
                primary
            )
        }

        fn display_name(&self) -> String {
            if self.monitor_name.is_empty() || self.monitor_name == self.adapter_name {
                self.adapter_name.clone()
            } else {
                format!("{} ({})", self.monitor_name, self.adapter_name)
            }
        }
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Rotation {
        Deg0,
        Deg90,
        Deg180,
        Deg270,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct CliArgs {
        screen_number: usize,
        rotation: Rotation,
    }

    impl Rotation {
        fn all() -> [Rotation; 4] {
            [Rotation::Deg0, Rotation::Deg90, Rotation::Deg180, Rotation::Deg270]
        }

        fn from_menu_number(value: usize) -> Option<Rotation> {
            match value {
                1 => Some(Rotation::Deg0),
                2 => Some(Rotation::Deg90),
                3 => Some(Rotation::Deg180),
                4 => Some(Rotation::Deg270),
                _ => None,
            }
        }

        fn as_raw(self) -> u32 {
            match self {
                Rotation::Deg0 => DMDO_DEFAULT,
                Rotation::Deg90 => DMDO_90,
                Rotation::Deg180 => DMDO_180,
                Rotation::Deg270 => DMDO_270,
            }
        }

        fn from_raw(value: u32) -> Rotation {
            match value {
                DMDO_90 => Rotation::Deg90,
                DMDO_180 => Rotation::Deg180,
                DMDO_270 => Rotation::Deg270,
                _ => Rotation::Deg0,
            }
        }

        fn label(self) -> &'static str {
            match self {
                Rotation::Deg0 => "0° (landscape)",
                Rotation::Deg90 => "90° (portrait)",
                Rotation::Deg180 => "180° (inverted landscape)",
                Rotation::Deg270 => "270° (inverted portrait)",
            }
        }
    }

    pub fn run() -> Result<()> {
        let cli_args = parse_cli_args()?;
        let displays = list_displays()?;
        if displays.is_empty() {
            bail!("No desktop-attached displays were found.");
        }

        println!("Available screens:\n");
        for (index, display) in displays.iter().enumerate() {
            println!("  {}. {}", index + 1, display.summary());
        }

        let selected_display = match cli_args {
            Some(args) => {
                let index = args.screen_number;
                if !(1..=displays.len()).contains(&index) {
                    bail!(
                        "Invalid screen '{}'. Please choose a value between 1 and {}.",
                        index,
                        displays.len()
                    );
                }
                &displays[index - 1]
            }
            None => match prompt_selection("Select a screen", displays.len())? {
                Some(index) => &displays[index],
                None => {
                    println!("Cancelled.");
                    return Ok(());
                }
            },
        };

        println!("\nRotation options for {}:\n", selected_display.display_name());
        let rotations = Rotation::all();
        for (index, rotation) in rotations.iter().enumerate() {
            println!("  {}. {}", index + 1, rotation.label());
        }

        let selected_rotation = match cli_args {
            Some(args) => args.rotation,
            None => match prompt_selection("Choose the rotation to apply", rotations.len())? {
                Some(index) => rotations[index],
                None => {
                    println!("Cancelled.");
                    return Ok(());
                }
            },
        };

        apply_rotation(selected_display, selected_rotation)?;
        println!(
            "\nRotation applied: {} -> {}",
            selected_display.display_name(),
            selected_rotation.label()
        );

        Ok(())
    }

    fn parse_cli_args() -> Result<Option<CliArgs>> {
        parse_cli_args_from(env::args().skip(1))
    }

    fn parse_cli_args_from<I, S>(args: I) -> Result<Option<CliArgs>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let args: Vec<String> = args.into_iter().map(|value| value.as_ref().to_string()).collect();
        if args.is_empty() {
            return Ok(None);
        }

        if args.len() != 2 {
            bail!(
                "Expected either no arguments or exactly 2 arguments: <screen> <rotation(1-4)>."
            );
        }

        let screen_number = args[0]
            .parse::<usize>()
            .with_context(|| format!("Invalid screen '{}'. Expected a number.", args[0]))?;

        if screen_number == 0 {
            bail!("Invalid screen '{}'. Screen numbering starts at 1.", screen_number);
        }

        let rotation_number = args[1]
            .parse::<usize>()
            .with_context(|| format!("Invalid rotation '{}'. Expected a number from 1 to 4.", args[1]))?;

        let rotation = Rotation::from_menu_number(rotation_number).with_context(|| {
            format!(
                "Invalid rotation '{}'. Please choose 1, 2, 3, or 4.",
                rotation_number
            )
        })?;

        Ok(Some(CliArgs {
            screen_number,
            rotation,
        }))
    }

    fn prompt_selection(prompt: &str, max: usize) -> Result<Option<usize>> {
        loop {
            print!("{} [1-{}, q to quit]: ", prompt, max);
            io::stdout().flush().context("Failed to flush stdout")?;

            let mut input = String::new();
            io::stdin()
                .read_line(&mut input)
                .context("Failed to read input")?;

            let trimmed = input.trim();
            if trimmed.eq_ignore_ascii_case("q") {
                return Ok(None);
            }

            if let Ok(value) = trimmed.parse::<usize>() {
                if (1..=max).contains(&value) {
                    return Ok(Some(value - 1));
                }
            }

            println!("Please enter a number between 1 and {} or q to quit.\n", max);
        }
    }

    fn list_displays() -> Result<Vec<DisplayInfo>> {
        let mut displays = Vec::new();
        let mut adapter_index = 0;

        loop {
            let mut adapter: DISPLAY_DEVICEW = unsafe { zeroed() };
            adapter.cb = size_of::<DISPLAY_DEVICEW>() as u32;

            let found = unsafe { EnumDisplayDevicesW(null(), adapter_index, &mut adapter, 0) };
            if found == 0 {
                break;
            }

            adapter_index += 1;

            let attached = (adapter.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) != 0;
            let mirrored = (adapter.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER) != 0;
            if !attached || mirrored {
                continue;
            }

            let adapter_name = utf16_to_string(&adapter.DeviceString);
            let device_name = utf16_to_string(&adapter.DeviceName);
            let monitor_name = get_monitor_name(&adapter.DeviceName);
            let (width, height, rotation) = current_display_state(&adapter.DeviceName)
                .with_context(|| format!("Failed to read settings for {}", adapter_name))?;
            let is_primary = (adapter.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) != 0;

            displays.push(DisplayInfo {
                device_name,
                adapter_name,
                monitor_name,
                width,
                height,
                rotation,
                is_primary,
            });
        }

        Ok(displays)
    }

    fn get_monitor_name(adapter_device_name: &[u16; 32]) -> String {
        let mut monitor: DISPLAY_DEVICEW = unsafe { zeroed() };
        monitor.cb = size_of::<DISPLAY_DEVICEW>() as u32;

        let found = unsafe { EnumDisplayDevicesW(adapter_device_name.as_ptr(), 0, &mut monitor, 0) };
        if found == 0 {
            return String::new();
        }

        utf16_to_string(&monitor.DeviceString)
    }

    fn current_display_state(device_name: &[u16; 32]) -> Result<(u32, u32, Rotation)> {
        let mut dev_mode: DEVMODEW = unsafe { zeroed() };
        dev_mode.dmSize = size_of::<DEVMODEW>() as u16;

        let ok = unsafe {
            EnumDisplaySettingsExW(device_name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dev_mode, 0)
        };

        if ok == 0 {
            bail!("EnumDisplaySettingsExW failed");
        }

        let orientation = unsafe { dev_mode.Anonymous1.Anonymous2.dmDisplayOrientation };
        Ok((
            dev_mode.dmPelsWidth,
            dev_mode.dmPelsHeight,
            Rotation::from_raw(orientation),
        ))
    }

    fn apply_rotation(display: &DisplayInfo, rotation: Rotation) -> Result<()> {
        let device_name = to_wide(&display.device_name);
        let mut dev_mode: DEVMODEW = unsafe { zeroed() };
        dev_mode.dmSize = size_of::<DEVMODEW>() as u16;

        let ok = unsafe {
            EnumDisplaySettingsExW(device_name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dev_mode, 0)
        };
        if ok == 0 {
            bail!("Unable to fetch the current display mode.");
        }

        let current = unsafe { dev_mode.Anonymous1.Anonymous2.dmDisplayOrientation };
        let target = rotation.as_raw();

        if requires_dimension_swap(current, target) {
            std::mem::swap(&mut dev_mode.dmPelsWidth, &mut dev_mode.dmPelsHeight);
        }

        dev_mode.Anonymous1.Anonymous2.dmDisplayOrientation = target;
        dev_mode.dmFields |= DM_DISPLAYORIENTATION | DM_PELSWIDTH | DM_PELSHEIGHT;

        let test_code = unsafe {
            ChangeDisplaySettingsExW(
                device_name.as_ptr(),
                &mut dev_mode,
                std::ptr::null_mut(),
                CDS_TEST,
                null(),
            )
        };
        ensure_disp_change_ok(test_code)?;

        let apply_code = unsafe {
            ChangeDisplaySettingsExW(
                device_name.as_ptr(),
                &mut dev_mode,
                std::ptr::null_mut(),
                CDS_UPDATEREGISTRY,
                null(),
            )
        };
        ensure_disp_change_ok(apply_code)
    }

    fn ensure_disp_change_ok(code: i32) -> Result<()> {
        match code {
            DISP_CHANGE_SUCCESSFUL => Ok(()),
            DISP_CHANGE_RESTART => bail!("The display accepted the change, but Windows requires a restart."),
            DISP_CHANGE_BADMODE => bail!("The selected rotation is not supported by this display."),
            DISP_CHANGE_FAILED => bail!("The display driver rejected the requested rotation."),
            DISP_CHANGE_BADPARAM => bail!("Windows rejected the request because one or more parameters were invalid."),
            DISP_CHANGE_BADFLAGS => bail!("Windows rejected the request because the flags were invalid."),
            DISP_CHANGE_NOTUPDATED => bail!("Windows could not persist the new display settings."),
            DISP_CHANGE_BADDUALVIEW => bail!("This display configuration is not compatible with the requested change."),
            other => bail!("Display change failed with code {}.", other),
        }
    }

    fn requires_dimension_swap(current: u32, target: u32) -> bool {
        (current % 2) != (target % 2)
    }

    fn utf16_to_string(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&ch| ch == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end]).trim().to_string()
    }

    fn to_wide(value: &str) -> Vec<u16> {
        OsStr::new(value).encode_wide().chain(std::iter::once(0)).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn swaps_dimensions_between_landscape_and_portrait() {
            assert!(requires_dimension_swap(DMDO_DEFAULT, DMDO_90));
            assert!(requires_dimension_swap(DMDO_180, DMDO_270));
            assert!(!requires_dimension_swap(DMDO_DEFAULT, DMDO_180));
            assert!(!requires_dimension_swap(DMDO_90, DMDO_270));
        }

        #[test]
        fn raw_rotation_mapping_is_stable() {
            assert_eq!(Rotation::from_raw(DMDO_DEFAULT), Rotation::Deg0);
            assert_eq!(Rotation::from_raw(DMDO_90), Rotation::Deg90);
            assert_eq!(Rotation::from_raw(DMDO_180), Rotation::Deg180);
            assert_eq!(Rotation::from_raw(DMDO_270), Rotation::Deg270);
        }

        #[test]
        fn cli_args_none_keeps_interactive_mode() {
            let parsed = parse_cli_args_from(std::iter::empty::<&str>()).unwrap();
            assert_eq!(parsed, None);
        }

        #[test]
        fn cli_args_parse_screen_and_rotation() {
            let parsed = parse_cli_args_from(["2", "4"]).unwrap();
            assert_eq!(
                parsed,
                Some(CliArgs {
                    screen_number: 2,
                    rotation: Rotation::Deg270,
                })
            );
        }

        #[test]
        fn cli_args_reject_invalid_rotation() {
            let error = parse_cli_args_from(["1", "5"]).unwrap_err();
            let message = format!("{error:#}");
            assert!(message.contains("Invalid rotation '5'"));
        }
    }
}
