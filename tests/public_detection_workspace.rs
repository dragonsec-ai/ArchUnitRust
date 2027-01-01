//! The shared detection fixture of the ArchUnit ports: a workspace of two crates, `app` and
//! `kernel`, with 17 violations that a port should report and five clean cases that it should
//! not. Each test checks one rule of the shared rule set against everything it reports. The
//! comment at the top of each fixture file names its case.

use std::path::PathBuf;

use archunit::{
    CheckOptions, Checkable, ViolationFactory, assert_passes, pattern, project_files_in,
    project_slices_in,
};

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/detection_workspace")
}

/// Renders each violation as its message, followed by its details indented by two spaces.
fn rendered(rule: &dyn Checkable) -> Vec<String> {
    rule.check()
        .expect("the detection workspace should be analyzable")
        .iter()
        .flat_map(|violation| {
            let rendered = ViolationFactory::from_violation(violation);
            let details = rendered
                .details
                .lines()
                .map(|line| format!("  {line}"))
                .collect::<Vec<_>>();
            std::iter::once(rendered.message).chain(details)
        })
        .collect()
}

#[test]
fn api_must_not_reach_infra_however_the_path_is_written() {
    // Cases 1 (`use`), 2 (path in a body), 3 (crate-root `pub use` facade), 4 (both branches of
    // `cfg_if!`), 4b (`#[cfg(windows)]`), 14 (`super::super`) and 17 (module alias). The clean
    // cases C1 (mentions in a doc comment and a string), C2 (a local `mod infra`) and C3
    // (api -> service) are not reported.
    let rule = project_files_in(workspace())
        .in_path("app/src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("app/src/infra/**");

    assert_eq!(
        rendered(&rule),
        [
            "File 'app/src/api/v14_relative.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v14_relative.rs:2:1 -> app/src/infra/db.rs   use super::super::infra::db::connect",
            "File 'app/src/api/v17_alias.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v17_alias.rs:5:5 -> app/src/infra/db.rs   backend::db::connect",
            "File 'app/src/api/v17_alias.rs' depends on forbidden file 'app/src/infra/mod.rs'.",
            "  app/src/api/v17_alias.rs:2:1 -> app/src/infra/mod.rs   use crate::infra as backend",
            "File 'app/src/api/v1_direct.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v1_direct.rs:2:1 -> app/src/infra/db.rs   use crate::infra::db::connect",
            "File 'app/src/api/v2_qualified.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v2_qualified.rs:3:5 -> app/src/infra/db.rs   crate::infra::db::connect",
            "File 'app/src/api/v3_facade.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v3_facade.rs:2:1 -> app/src/infra/db.rs   use crate::Database",
            "  app/src/api/v3_facade.rs:5:5 -> app/src/infra/db.rs   Database::default",
            "File 'app/src/api/v4_cfg_if.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v4_cfg_if.rs:2:1 -> app/src/infra/db.rs   use crate::infra::db::connect",
            "File 'app/src/api/v4_cfg_if_other.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v4_cfg_if_other.rs:2:1 -> app/src/infra/db.rs   use crate::infra::db::connect",
            "File 'app/src/api/v4b_windows.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/api/v4b_windows.rs:2:1 -> app/src/infra/db.rs   use crate::infra::db::connect",
        ]
    );
}

#[test]
fn an_import_in_test_code_is_no_production_dependency_once_test_code_is_excluded() {
    // Case 6: `service/v6_tested_service.rs` imports infra only in `#[cfg(test)] mod tests`. Test
    // code is read by default, as in 1.0, so the rule sees the import until the check leaves test
    // code out.
    let rule = project_files_in(workspace())
        .in_path("app/src/service/**")
        .should_not()
        .depend_on_files()
        .in_path("app/src/infra/**");

    assert_eq!(
        rendered(&rule),
        [
            "File 'app/src/service/v6_tested_service.rs' depends on forbidden file 'app/src/infra/db.rs'.",
            "  app/src/service/v6_tested_service.rs:11:5 -> app/src/infra/db.rs   use crate::infra::db::connect",
        ]
    );
    assert_passes!(rule, CheckOptions::new().with_test_code_excluded(true));
}

#[test]
fn domain_must_not_reach_the_storage_module_through_its_file_or_directory() {
    // Case 5: `storage` uses the Rust 2018 layout, `storage.rs` next to `storage/sql.rs`, and
    // re-exports `SqlStore` from its child.
    let module_file = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_files()
        .in_path("app/src/storage.rs");
    let directory = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_files()
        .in_path("app/src/storage/**");
    // One glob covers the module file and the directory.
    let whole_module = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_files()
        .in_path("app/src/storage**");

    let storage_rs = [
        "File 'app/src/domain/v5_storage_2018.rs' depends on forbidden file 'app/src/storage.rs'.",
        "  app/src/domain/v5_storage_2018.rs:2:1 -> app/src/storage.rs   use crate::storage::SqlStore",
        "  app/src/domain/v5_storage_2018.rs:5:5 -> app/src/storage.rs   SqlStore::open",
    ];
    let sql_rs = [
        "File 'app/src/domain/v5_storage_2018.rs' depends on forbidden file 'app/src/storage/sql.rs'.",
        "  app/src/domain/v5_storage_2018.rs:2:1 -> app/src/storage/sql.rs   use crate::storage::SqlStore",
        "  app/src/domain/v5_storage_2018.rs:5:5 -> app/src/storage/sql.rs   SqlStore::open",
    ];
    assert_eq!(rendered(&module_file), storage_rs);
    assert_eq!(rendered(&directory), sql_rs);
    assert_eq!(rendered(&whole_module), [storage_rs, sql_rs].concat());
}

#[test]
fn cycles_are_reported_and_a_parent_with_its_child_is_none() {
    // Cases 7a (two files, one leg in a signature and a body) and 7b (four files through
    // `use super::...`). C4: `domain/order.rs` uses its parent's error type while the parent
    // declares and re-exports it, which is no cycle once the rule ignores module facades.
    let cycles = project_files_in(workspace())
        .in_path("app/src/cyc/**")
        .should()
        .have_no_cycles();

    assert_eq!(
        rendered(&cycles),
        [
            "Cycle: app/src/cyc/two_a.rs -> app/src/cyc/two_b.rs -> app/src/cyc/two_a.rs.",
            "  app/src/cyc/two_a.rs:3:22 -> app/src/cyc/two_b.rs   super::two_b::B",
            "  app/src/cyc/two_a.rs:4:5 -> app/src/cyc/two_b.rs   super::two_b::B",
            "  app/src/cyc/two_b.rs:1:1 -> app/src/cyc/two_a.rs   use super::two_a::A",
            "Cycle: app/src/cyc/four_w.rs -> app/src/cyc/four_x.rs -> app/src/cyc/four_y.rs -> app/src/cyc/four_z.rs -> app/src/cyc/four_w.rs.",
            "  app/src/cyc/four_w.rs:2:1 -> app/src/cyc/four_x.rs   use super::four_x::X",
            "  app/src/cyc/four_x.rs:2:1 -> app/src/cyc/four_y.rs   use super::four_y::Y",
            "  app/src/cyc/four_y.rs:2:1 -> app/src/cyc/four_z.rs   use super::four_z::Z",
            "  app/src/cyc/four_z.rs:2:1 -> app/src/cyc/four_w.rs   use super::four_w::W",
        ]
    );
    let domain = || {
        project_files_in(workspace())
            .in_path("app/src/domain**")
            .should()
            .have_no_cycles()
    };
    assert_passes!(domain().ignoring_module_facades());
    // Every dependency counts by default, as in 1.0.
    assert_eq!(
        rendered(&domain()),
        [
            "Cycle: app/src/domain.rs -> app/src/domain/order.rs -> app/src/domain.rs.",
            "  app/src/domain.rs:1:1 -> app/src/domain/order.rs   mod order",
            "  app/src/domain.rs:8:1 -> app/src/domain/order.rs   pub use order::Order",
            "  app/src/domain/order.rs:2:1 -> app/src/domain.rs   use super::DomainError",
        ]
    );
}

#[test]
fn a_feature_must_not_depend_on_another_feature() {
    // Case 8: `features/shipping/label.rs` imports billing's `Invoice`.
    let rule = project_slices_in(workspace())
        .defined_by("app/src/features/(**)/")
        .should_not()
        .contain_dependency("shipping", "billing");

    assert_eq!(
        rendered(&rule),
        [
            "Slice 'shipping' depends on forbidden slice 'billing'.",
            "  app/src/features/shipping/label.rs:2:1 -> app/src/features/billing/invoice.rs   use crate::features::billing::invoice::Invoice",
        ]
    );
}

#[test]
fn files_must_follow_the_naming_and_location_conventions() {
    // Case 11a: a service file not named `*_service.rs`. Case 11b: a repository outside infra.
    let naming = project_files_in(workspace())
        .in_path(pattern("app/src/service/*").except_with_name("mod.rs"))
        .should()
        .have_name("*_service.rs");
    let location = project_files_in(workspace())
        .with_name("*_repository.rs")
        .should()
        .be_in_path("app/src/infra/**");

    assert_eq!(
        rendered(&naming),
        [
            "File 'app/src/service/payment_svc.rs' does not match the required filename pattern \"*_service.rs\"."
        ]
    );
    assert_eq!(
        rendered(&location),
        [
            "File 'app/src/api/user_repository.rs' does not match the required path pattern \"app/src/infra/**\"."
        ]
    );
}

#[test]
fn domain_must_not_use_an_http_client_or_the_file_system() {
    // Case 9b: `use reqwest::Client;`. Case 9a: `std::fs::read_to_string` in a body. Uses of
    // `std::collections` in `domain/pricing.rs` are no violation of the `std::fs` rule.
    let http = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_external_modules()
        .matching("reqwest");
    let file_system = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_external_modules()
        .matching("std::fs");

    assert_eq!(
        rendered(&http),
        [
            "File 'app/src/domain/v9_http.rs' depends on forbidden external module 'reqwest'.",
            "  app/src/domain/v9_http.rs:2:1 -> reqwest   use reqwest::Client",
            "  app/src/domain/v9_http.rs:5:5 -> reqwest   Client::new",
        ]
    );
    assert_eq!(
        rendered(&file_system),
        [
            "File 'app/src/domain/v9_fs.rs' depends on forbidden external module 'std::fs'.",
            "  app/src/domain/v9_fs.rs:3:5 -> std   std::fs::read_to_string",
        ]
    );
}

#[test]
fn domain_must_not_reach_a_module_of_another_workspace_crate() {
    // Case 10: `kernel::telemetry::emit(..)`, while `kernel::money` stays allowed.
    let file_rule = project_files_in(workspace())
        .in_path("app/src/domain/**")
        .should_not()
        .depend_on_files()
        .in_path("kernel/src/telemetry.rs");

    assert_eq!(
        rendered(&file_rule),
        [
            "File 'app/src/domain/v10_cross_crate.rs' depends on forbidden file 'kernel/src/telemetry.rs'.",
            "  app/src/domain/v10_cross_crate.rs:3:5 -> kernel/src/telemetry.rs   kernel::telemetry::emit",
        ]
    );

    // A dependency on a crate of the workspace is a dependency on its files, so an external
    // module rule does not see it.
    assert_passes!(
        project_files_in(workspace())
            .in_path("app/src/domain/**")
            .should_not()
            .depend_on_external_modules()
            .matching("kernel::telemetry")
    );
}
