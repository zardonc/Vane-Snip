use vane_core::runtime::Background;

#[test]
fn background_result_is_received_outside_the_tokio_executor() {
    let background = Background::new().unwrap();
    let result = background.dispatch(async { 42 });
    assert_eq!(result.recv_blocking().unwrap(), 42);
    assert!(result.recv_blocking().is_err());
}
