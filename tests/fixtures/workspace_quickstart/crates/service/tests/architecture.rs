use archunit::{assert_passes, project_layers_in};

#[test]
fn api_stays_out_of_storage() {
    let rule = project_layers_in(env!("CARGO_MANIFEST_DIR"))
        .layer("api")
        .defined_by("crates/service/src/api.rs")
        .layer("storage")
        .defined_by("crates/storage/src/**")
        .where_layer("api")
        .may_not_depend_on_layers(&["storage"]);

    assert_passes!(rule);
}
