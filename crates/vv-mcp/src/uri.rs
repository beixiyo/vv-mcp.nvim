//! 将 CLI/MCP 接收的本地路径或 file URI 转换为原生路径

use std::path::{Path, PathBuf};

/// 文件系统继续使用 canonicalize 原值；只在传给编辑器或路由比较时移除 Win32 扩展前缀
pub fn editor_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if !cfg!(windows)
        && !raw.starts_with(r"\\")
        && !raw.starts_with("//")
        && raw.as_bytes().get(1) != Some(&b':')
    {
        return raw.into_owned();
    }
    let value = raw.replace('\\', "/");
    if let Some(rest) = value.strip_prefix("//?/") {
        if rest
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("UNC/"))
        {
            return format!("//{}", &rest[4..]);
        }
        if rest.as_bytes().get(1..3) == Some(b":/") {
            return rest.to_owned();
        }
    }
    value
}

pub fn native_path(input: &str) -> Result<PathBuf, String> {
    if !input
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
    {
        return Ok(PathBuf::from(input));
    }
    let rest = input[5..].split(['?', '#']).next().unwrap_or_default();
    let encoded = rest.strip_prefix("//").unwrap_or(rest);
    let encoded = if encoded
        .get(..10)
        .is_some_and(|name| name.eq_ignore_ascii_case("localhost/"))
    {
        &encoded[9..]
    } else if encoded.starts_with('/') || encoded.as_bytes().get(1..3) == Some(b":/") {
        encoded
    } else {
        return Err(format!("remote file URI is not supported: {input}"));
    };
    let decoded = decode_percent(encoded)?;

    #[cfg(windows)]
    let decoded = decoded
        .strip_prefix('/')
        .filter(|path| path.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(&decoded)
        .to_owned();

    Ok(PathBuf::from(decoded))
}

fn decode_percent(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] != b'%' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        let hex = bytes
            .get(index + 1..index + 3)
            .ok_or_else(|| format!("invalid percent encoding in file URI: {input}"))?;
        let hex = std::str::from_utf8(hex).map_err(|error| error.to_string())?;
        let byte = u8::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid percent encoding in file URI: {input}"))?;
        decoded.push(byte);
        index += 3;
    }

    String::from_utf8(decoded).map_err(|error| format!("file URI path is not UTF-8: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_encoded_file_uri() {
        assert_eq!(
            native_path("file:///tmp/my%20project/main.ts").unwrap(),
            PathBuf::from("/tmp/my project/main.ts")
        );
        assert_eq!(
            native_path("FILE://LOCALHOST/tmp/a%23b?query#fragment").unwrap(),
            PathBuf::from("/tmp/a#b")
        );
        assert!(native_path("file://server/share/main.ts").is_err());
        assert!(native_path("file://localhost.example/share/main.ts").is_err());
    }
}
