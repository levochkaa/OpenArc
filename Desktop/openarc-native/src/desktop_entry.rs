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
    // Pass it as an argument to a fixed command. Neither the program nor the
    // links form part of the script. env would read paths with '=' as assignments.
    if executable.contains('%') {
        let forward = argument(r#"exec "$@""#);
        format!("/bin/sh -c {forward} openarc {executable}")
    } else {
        executable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_in_a_program_or_argument_is_literal() {
        let launch = command(Path::new("/opt/100%/%U app=1"));
        assert_eq!(launch, format!(r#"/bin/sh -c {} openarc "/opt/100%%/%%U app=1""#, argument(r#"exec "$@""#)));
        assert_eq!(argument("100% %f"), r#""100%% %%f""#);
        assert_eq!(value("/opt/100%/%U app"), "/opt/100%/%U app");
    }

    #[test]
    fn key_file_and_command_quoting_are_separate() {
        assert_eq!(argument("a\\b\n\t\r"), r#""a\\\\b\n\t\r""#);
        assert_eq!(argument("\"$`"), r#""\\"\\$\\`""#);
    }
}
