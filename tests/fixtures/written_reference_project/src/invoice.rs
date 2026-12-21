#[cfg_attr(feature = "reports", derive(crate::report::Summary))]
pub struct Invoice {
    pub number: u32,
}
