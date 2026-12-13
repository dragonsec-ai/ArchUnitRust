pub(crate) use crate::gen::*;

pub fn render() -> u32 {
    println!("{}", crate::gen::value());
    let _name = stringify!(crate::db::Pool);
    let _query = format!("{}", crate::db::query());
    pub(crate) use crate::util::helper as h;
    h();
    0
}
