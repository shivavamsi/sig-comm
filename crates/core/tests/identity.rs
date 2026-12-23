#[test]
fn names_the_product_and_its_release() {
    assert_eq!(sig_comm_core::PRODUCT, "sig-comm");
    let numbers: Vec<_> = sig_comm_core::VERSION
        .split('.')
        .map(str::parse::<u32>)
        .collect();
    assert_eq!(numbers.len(), 3);
    assert!(numbers.iter().all(Result::is_ok));
}
