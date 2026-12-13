#[macro_export]
macro_rules! inner {
    () => {
        1
    };
}

#[macro_export]
macro_rules! outer {
    () => {
        $crate::inner!()
    };
}

#[macro_export]
macro_rules! borrow_it {
    ($value:expr) => {{
        fn pass<'a>(value: &'a ::core::primitive::u8) -> &'a ::core::primitive::u8 {
            value
        }
        pass($value)
    }};
}

#[macro_export]
macro_rules! skip_verbatim {
    ($name:ident::Verbatim) => {};
    ($name:ident::$variant:ident) => {};
}

#[macro_export]
macro_rules! audit {
    ($event:expr) => {
        $crate::util::record($event)
    };
}
