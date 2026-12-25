use crate::{Result, ToolyError};

/// Strips non-ASCII characters and control characters (preserving tabs/newlines as spaces)
/// so logs and error diagnostics remain strictly 7-bit ASCII.
pub fn sanitize_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else if ch == '\r' || ch == '\n' || ch == '\t' {
            out.push(' ');
        } else {
            out.push('?');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quotes an argument safely for Windows command lines (`net.exe`, `netsh.exe`, etc.),
/// rejecting embedded control characters to block argument injection.
pub fn quote_windows_arg(value: &str) -> Result<String> {
    if value.chars().any(|c| c.is_control()) {
        return Err(ToolyError::Validation(
            "Argument contains disallowed control characters.".into(),
        ));
    }

    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in value.chars() {
        match ch {
            '\\' => {
                backslashes += 1;
            }
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    Ok(out)
}

/// Formats a byte count into human-readable units (B, KB, MB, GB).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}
