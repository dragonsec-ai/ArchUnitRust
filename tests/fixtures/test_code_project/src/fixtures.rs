#![cfg(test)]

use crate::infra::connect;

pub fn ready() {
    connect();
}
