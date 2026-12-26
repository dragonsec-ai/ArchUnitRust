// CLEAN: api -> service is allowed.
use crate::service::order_service::place_order;

pub fn post_order(cents: i64) -> bool {
    place_order(cents)
}
