use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::domains::apps::OutlookService;
use tooly_core::safety::{AtomicRegistryService, ProcessLockGuard, ResourceGuard};
use tooly_core::traits::{FileSystemService, RegistryService, RegistryValue};
use tooly_tests::doubles::{FakeFileSystem, FakeProcessRunner, FakeRegistry};

#[tokio::test]
async fn outlook_profile_scoped_repair_does_not_touch_sibling_profiles() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let atomic = Arc::new(AtomicRegistryService::new(
        reg.clone(),
        fs.clone(),
        None,
        r"C:\Temp\Backups",
    ));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));
    let res_guard = Arc::new(ResourceGuard::new(fs.clone(), None));
    let outlook = OutlookService::new(
        reg.clone(),
        atomic,
        fs.clone(),
        lock,
        res_guard,
        runner,
        None,
        None,
    );

    let roaming = r"C:\Users\TestUser\AppData\Roaming\Microsoft\Outlook";
    fs.write_bytes(&format!("{roaming}\\ProfileA.srs"), b"a")
        .unwrap();
    fs.write_bytes(&format!("{roaming}\\ProfileB.srs"), b"b")
        .unwrap();
    fs.write_bytes(&format!("{roaming}\\ProfileA.xml"), b"a")
        .unwrap();
    fs.write_bytes(&format!("{roaming}\\ProfileB.xml"), b"b")
        .unwrap();

    reg.set_value(
        r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles\ProfileA",
        "NavPane",
        &RegistryValue::Binary(vec![1]),
    )
    .unwrap();
    reg.set_value(
        r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles\ProfileB",
        "NavPane",
        &RegistryValue::Binary(vec![2]),
    )
    .unwrap();

    let ct = CancellationToken::new();
    let res = outlook
        .quick_mail_and_cache_repair(Some("ProfileA"), &ct)
        .await;
    assert!(res.success);

    // ProfileA reset; ProfileB completely untouched
    assert!(!fs.file_exists(&format!("{roaming}\\ProfileA.srs")));
    assert!(!fs.file_exists(&format!("{roaming}\\ProfileA.xml")));
    assert!(!reg.value_exists(
        r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles\ProfileA",
        "NavPane"
    ));

    assert!(fs.file_exists(&format!("{roaming}\\ProfileB.srs")));
    assert!(fs.file_exists(&format!("{roaming}\\ProfileB.xml")));
    assert!(reg.value_exists(
        r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles\ProfileB",
        "NavPane"
    ));
}
