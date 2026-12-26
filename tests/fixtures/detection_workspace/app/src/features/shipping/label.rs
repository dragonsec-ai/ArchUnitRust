// VIOLATION 8: cross-feature (slice) dependency shipping -> billing.
use crate::features::billing::invoice::Invoice;

pub fn label_for(invoice: &Invoice) -> String {
    format!("label-{}", invoice.number)
}
