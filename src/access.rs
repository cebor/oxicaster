//! Lets the user open the device, by the udev rule that an AppImage cannot bring along.

use std::process::{Command, Stdio};

use crate::device::UDEV_RULE;

const ASK: &str = "pkexec";

/// Writes the rule it is given, and has it apply to a Streamer X that is plugged in
/// already, also to its drive with the sounds. It sends nothing to the device.
const SCRIPT: &str = r#"set -e
mkdir -p /etc/udev/rules.d
printf '%s' "$1" > /etc/udev/rules.d/70-oxicaster.rules
chmod 644 /etc/udev/rules.d/70-oxicaster.rules
udevadm control --reload
udevadm trigger --action=change --subsystem-match=hidraw
udevadm trigger --action=change --subsystem-match=block --property-match=ID_VENDOR_ID=19f7
udevadm settle --timeout=5
"#;

/// Whether the system has a way to ask for the password.
pub fn can_ask() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(ASK).is_file()))
}

/// Sets up the rule, for which the system asks for a password. False when the user does not
/// want to give it.
pub fn allow() -> Result<bool, String> {
    let output = Command::new(ASK)
        .args(["/bin/sh", "-c", SCRIPT, "sh", UDEV_RULE])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{ASK}: {e}"))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(126) => Ok(false),
        _ => {
            let said = String::from_utf8_lossy(&output.stderr);
            let why = said.lines().map(str::trim).rfind(|line| {
                // pkexec ends with this, after the reason.
                !line.is_empty() && *line != "This incident has been reported."
            });
            Err(why.map_or_else(
                || output.status.to_string(),
                |why| why.trim_end_matches('.').to_owned(),
            ))
        }
    }
}
