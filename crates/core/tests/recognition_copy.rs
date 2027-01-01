use vane_core::recognition::markdown_table_to_tsv;

#[test]
fn gfm_table_copy_preserves_escaped_pipes_and_inline_text() {
    let markdown =
        "A caption\n\n| Name | Value |\n| :--- | ---: |\n| **Ada** | x\\|y |\n| `code` | 42 |";
    assert_eq!(
        markdown_table_to_tsv(markdown).unwrap(),
        "Name\tValue\nAda\tx|y\ncode\t42"
    );
    assert!(markdown_table_to_tsv("no table").is_none());
}
