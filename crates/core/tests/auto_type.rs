use vane_core::recognition::{AutoTypeParser, RecognizedType};

#[test]
fn fragmented_type_header_is_removed_without_delaying_body() {
    let mut parser = AutoTypeParser::default();
    assert_eq!(parser.push("TY"), "");
    assert_eq!(parser.push("PE=TABLE\r"), "");
    assert_eq!(parser.push("\n| a | b |"), "| a | b |");
    assert_eq!(parser.kind(), Some(RecognizedType::Table));
    assert_eq!(parser.push("\n| 1 | 2 |"), "\n| 1 | 2 |");
    assert_eq!(parser.finish(), "");
}

#[test]
fn invalid_or_unterminated_header_preserves_every_character() {
    for source in ["TYPE=BOGUS\nhello", "plain answer\nhello", "TYPE=TABLE"] {
        let mut parser = AutoTypeParser::default();
        let mut output = String::new();
        for c in source.chars() {
            output.push_str(&parser.push(&c.to_string()));
        }
        output.push_str(&parser.finish());
        assert_eq!(output, source);
        assert_eq!(parser.kind(), None);
    }
}
