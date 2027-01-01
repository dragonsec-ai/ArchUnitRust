use kernel::Money;
use kernel::telemetry;

pub fn audited() -> Money {
    kernel::telemetry::emit("priced");
    telemetry::emit("again");
    Money
}
