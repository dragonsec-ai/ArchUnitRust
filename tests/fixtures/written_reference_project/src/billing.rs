pub fn charge(amount: u32) -> u32 {
    println!("charging {amount} of {}", crate::checkout::total());
    amount
}
