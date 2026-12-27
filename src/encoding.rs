use chardetng::EncodingDetector;
use encoding_rs::Encoding;
use similar::{Algorithm, capture_diff_slices_deadline};
use std::path::Path;
use std::time::{Duration, Instant};

/// Return true if the byte slice looks like binary (contains null bytes in first 8KB).
pub fn is_binary(data: &[u8]) -> bool {
    let check = &data[..data.len().min(8192)];
    check.contains(&0u8)
}

/// Detect encoding of raw bytes and decode to String.
/// Returns (decoded_text, encoding_name).
pub fn decode_file(bytes: &[u8]) -> (String, &'static str) {
    // Check for BOM first
    if let Some((text, encoding)) = try_bom(bytes) {
        return (text, encoding);
    }

    // Use chardetng for detection
    let mut detector = EncodingDetector::new();
    detector.feed(bytes, true);
    let encoding = detector.guess(None, true);

    let (cow, _, had_errors) = encoding.decode(bytes);
    let name = encoding.name();

    if had_errors {
        // Fallback to lossy UTF-8
        (String::from_utf8_lossy(bytes).into_owned(), "UTF-8 (lossy)")
    } else {
        (cow.into_owned(), name)
    }
}

/// テキスト比較用の読み込み。単独の `\r` を `\r\n` にして行分割できるようにする (#88)。
pub fn decode_text_file(bytes: &[u8]) -> (String, &'static str) {
    let (text, name) = decode_file(bytes);
    if !text.contains('\r') {
        return (text, name);
    }
    // `\n` にしないのは、had_cr が消えて CR と LF のファイルが同一と判定されるため。
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\r' && chars.peek() != Some(&'\n') {
            out.push('\n');
        }
    }
    (out, name)
}

fn try_bom(bytes: &[u8]) -> Option<(String, &'static str)> {
    // UTF-8 BOM
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8_lossy(&bytes[3..]).into_owned();
        return Some((text, "UTF-8 (BOM)"));
    }
    // UTF-16 LE BOM
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (cow, _, _) = encoding_rs::UTF_16LE.decode(bytes);
        return Some((cow.into_owned(), "UTF-16 LE"));
    }
    // UTF-16 BE BOM
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (cow, _, _) = encoding_rs::UTF_16BE.decode(bytes);
        return Some((cow.into_owned(), "UTF-16 BE"));
    }
    None
}

/// Detect the dominant line ending type from raw file bytes.
pub fn detect_eol(bytes: &[u8]) -> &'static str {
    // F12: not `contains(&b'\n')` for LF — every CRLF has a \n too, so CRLF-only files read as Mixed.
    // 先頭だけで打ち切らない。後ろの改行が先頭の種類に書き換わるため (#89)。
    let (mut crlf, mut cr, mut lf) = (false, false, false);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if bytes.get(i + 1) == Some(&b'\n') {
                crlf = true;
                i += 2;
                continue;
            }
            cr = true;
        } else if bytes[i] == b'\n' {
            lf = true;
        }
        i += 1;
    }
    match (crlf, cr, lf) {
        (false, false, false) => "",
        (true, false, false) => "CRLF",
        (false, true, false) => "CR",
        (false, false, true) => "LF",
        _ => "Mixed",
    }
}

/// 保存用に `\n` 区切りの本文を元ファイルの改行コードへ戻す (#75)。
/// `eol` は `detect_eol` の戻り値。"CRLF"/"CR" のみ変換し、LF/Mixed/空は LF のまま。
pub fn apply_eol(text: &str, eol: &str) -> String {
    // 先に揃えるのは、CSV のセル内の \r\n が \r\r\n にならないようにするため。
    match eol {
        "CRLF" => text.replace("\r\n", "\n").replace('\n', "\r\n"),
        "CR" => text.replace("\r\n", "\n").replace('\n', "\r"),
        _ => text.to_string(),
    }
}

/// 行を (本文, 改行) に分ける。改行は `\r\n` / `\n` / 単独の `\r`。
fn split_eols(mut text: &str) -> Vec<(&str, &str)> {
    let mut lines = Vec::new();
    while !text.is_empty() {
        let start = text.find(['\r', '\n']).unwrap_or(text.len());
        let len = if text[start..].starts_with("\r\n") {
            2
        } else {
            usize::from(start < text.len())
        };
        lines.push((&text[..start], &text[start..start + len]));
        text = &text[start + len..];
    }
    lines
}

/// `\n` 区切りの `text` に、`original` の対応する行の改行コードを付け直す (#89)。
pub fn restore_mixed_eol(text: &str, original: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let new = split_eols(&text);
    let old = split_eols(original);
    let old_lines: Vec<&str> = old.iter().map(|l| l.0).collect();
    let new_lines: Vec<&str> = new.iter().map(|l| l.0).collect();
    // 期限を付けるのは、大きく書き換わった巨大ファイルで保存が固まらないようにするため。
    let ops = capture_diff_slices_deadline(
        Algorithm::RawMyers,
        &old_lines,
        &new_lines,
        Some(Instant::now() + Duration::from_secs(1)),
    );

    let mut last = old
        .iter()
        .map(|l| l.1)
        .find(|e| !e.is_empty())
        .unwrap_or("\n");
    let mut out = String::with_capacity(text.len() + new.len());
    for op in ops {
        let old_range = op.old_range();
        for (k, i) in op.new_range().enumerate() {
            let (line, new_eol) = new[i];
            // 一致・置換は同じ位置の元の行。追加分と改行の無い元の最終行は直前の改行。
            if k < old_range.len() {
                let old_eol = old[old_range.start + k].1;
                if !old_eol.is_empty() {
                    last = old_eol;
                }
            }
            out.push_str(line);
            if !new_eol.is_empty() {
                out.push_str(last);
            }
        }
    }
    out
}

/// 保存するバイト列を作る。"Mixed" は上書き前の `path` の内容から行ごとの改行を引き継ぐので、
/// 書き込みより先に呼ぶこと。
pub fn encode_for_save(text: &str, eol: &str, encoding: &str, path: Option<&Path>) -> Vec<u8> {
    let original = path
        .filter(|_| eol == "Mixed")
        .and_then(|p| std::fs::read(p).ok());
    let text = match original {
        Some(bytes) => restore_mixed_eol(text, &decode_file(&bytes).0),
        None => apply_eol(text, eol),
    };
    encode_text(&text, encoding)
}

/// 既存ファイルの改行コードを検出する。読めなければ空文字 (= LF 扱い)。
pub fn detect_eol_of_file(path: &std::path::Path) -> &'static str {
    std::fs::read(path).map(|b| detect_eol(&b)).unwrap_or("")
}

/// Encode text back to the specified encoding.
pub fn encode_text(text: &str, encoding_name: &str) -> Vec<u8> {
    if encoding_name.starts_with("UTF-8") {
        if encoding_name.contains("BOM") {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(text.as_bytes());
            bytes
        } else {
            text.as_bytes().to_vec()
        }
    } else if let Some(encoding) = Encoding::for_label(encoding_name.as_bytes()) {
        let (cow, _, _) = encoding.encode(text);
        cow.into_owned()
    } else {
        text.as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_text_file_turns_lone_cr_into_crlf() {
        // What: 単独の \r だけが \r\n になり、\r\n と \n は変わらない。
        assert_eq!(
            decode_text_file(b"a\rb\r\nc\nd\r\re\r").0,
            "a\r\nb\r\nc\nd\r\n\r\ne\r\n"
        );
    }

    #[test]
    fn apply_eol_converts_only_crlf_and_cr() {
        // What: CRLF/CR は \n を置換し、LF/Mixed/空はそのまま。
        assert_eq!(apply_eol("a\nb\n", "CRLF"), "a\r\nb\r\n");
        assert_eq!(apply_eol("a\nb\n", "CR"), "a\rb\r");
        assert_eq!(apply_eol("a\nb\n", "LF"), "a\nb\n");
        assert_eq!(apply_eol("a\nb\n", "Mixed"), "a\nb\n");
        assert_eq!(apply_eol("a\nb\n", ""), "a\nb\n");
        // 往復: CRLF バイト列 -> 行分割 -> 結合 -> 戻すと元のバイト列になる
        let orig = "x\r\ny\r\n";
        let joined: String = orig.lines().map(|l| format!("{}\n", l)).collect();
        assert_eq!(apply_eol(&joined, detect_eol(orig.as_bytes())), orig);
    }

    #[test]
    fn detect_eol_classifies_lf_cr_crlf_mixed_empty_and_boundary_truncation() {
        // What: detect_eol tells LF/CR/CRLF/Mixed/"" apart, and a \r cut off at
        // the 64KiB scan limit changes nothing (F12).
        assert_eq!(detect_eol(b"a\nb\n"), "LF");
        assert_eq!(detect_eol(b"a\r\nb\r\n"), "CRLF");
        assert_eq!(detect_eol(b"a\rb\r"), "CR");
        assert_eq!(detect_eol(b"a\r\nb\n"), "Mixed");
        assert_eq!(detect_eol(b""), "");
        assert_eq!(detect_eol(b"abc"), "");
    }

    #[test]
    fn detect_eol_scans_past_64kib() {
        // What: 64KiB より後ろにだけ違う改行があっても Mixed になる。
        let mut bytes = b"a\r\n".to_vec();
        bytes.resize(70000, b'a');
        bytes.push(b'\n');
        assert_eq!(detect_eol(&bytes), "Mixed");
    }

    #[test]
    fn apply_eol_does_not_double_cr() {
        // What: 本文にすでにある \r\n (CSV のセル内改行) が \r\r\n にならない。
        assert_eq!(apply_eol("\"x\r\ny\"\n", "CRLF"), "\"x\r\ny\"\r\n");
        assert_eq!(apply_eol("\"x\r\ny\"\n", "CR"), "\"x\ry\"\r");
    }

    #[test]
    fn restore_mixed_eol_keeps_eol_of_untouched_lines() {
        // What: 全行一致・編集・追加・削除・\r 混在・末尾改行なしで、各行の改行が期待どおりになる。
        let orig = "a\r\nb\nc\rd\r\n";
        let cases = [
            ("a\nb\nc\nd\n", orig),
            ("a\nB\nc\nd\n", "a\r\nB\nc\rd\r\n"),
            ("a\nb\nnew\nc\nd\n", "a\r\nb\nnew\nc\rd\r\n"),
            ("new\na\nb\nc\nd\n", "new\r\na\r\nb\nc\rd\r\n"),
            ("a\nc\nd\n", "a\r\nc\rd\r\n"),
            ("a\r\nb\nc\nd\n", orig),
        ];
        for (text, expected) in cases {
            assert_eq!(restore_mixed_eol(text, orig), expected, "{text:?}");
        }
        // 改行の無い最終行は直前の行の改行を使う
        assert_eq!(restore_mixed_eol("a\nb\n", "a\r\nb"), "a\r\nb\r\n");
    }

    #[test]
    fn encode_for_save_restores_mixed_eol_from_existing_file() {
        // What: Mixed は既存ファイルの改行を保ち、読めなければ LF のまま。
        let path = std::env::temp_dir().join(format!("winxmerge-enc-{}", std::process::id()));
        std::fs::write(&path, "a\r\nb\n").unwrap();
        let save = |p| encode_for_save("a\nb\n", "Mixed", "UTF-8 (BOM)", p);
        assert_eq!(save(Some(path.as_path())), b"\xEF\xBB\xBFa\r\nb\n");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(save(Some(path.as_path())), b"\xEF\xBB\xBFa\nb\n");
        assert_eq!(save(None), b"\xEF\xBB\xBFa\nb\n");
    }
}
