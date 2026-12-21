//! Linux desktop files use two layers of escaping. The key file reader decodes the
//! value first, then the launcher splits Exec into arguments and expands field codes.

use std::path::Path;

pub(super) fn value(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

pub(super) fn argument(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(c);
    }
    quoted.push('"');
    value(&quoted)
}

pub(super) fn command(program: &Path) -> String {
    let executable = argument(&program.to_string_lossy());
    // GIO checks the first token for existence before it expands %% into %.
    // Keep the path as a single argument in that case. No shell interprets it.
    if executable.contains('%') { format!("/usr/bin/env {executable}") } else { executable }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_in_a_program_or_argument_is_literal() {
        assert_eq!(command(Path::new("/opt/100%/%U app")), r#"/usr/bin/env "/opt/100%%/%%U app""#);
        assert_eq!(argument("100% %f"), r#""100%% %%f""#);
        assert_eq!(value("/opt/100%/%U app"), "/opt/100%/%U app");
    }

    #[test]
    fn key_file_and_command_quoting_are_separate() {
        assert_eq!(argument("a\\b\n\t\r"), r#""a\\\\b\n\t\r""#);
        assert_eq!(argument("\"$`"), r#""\\"\\$\\`""#);
    }
}
