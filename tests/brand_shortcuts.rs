#[path = "../src/install/brand_shortcuts.rs"]
mod brand_shortcuts;
#[path = "../src/install/wintools_links.rs"]
mod wintools_links;

#[test]
fn managed_links_upgrade_without_retargeting_owner_shortcuts() {
    brand_shortcuts::native_fixture();
}
