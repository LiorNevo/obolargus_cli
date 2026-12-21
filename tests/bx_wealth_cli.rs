//! BX Wealth CLI surface tests.

use std::fs;
use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_obolargus-cli"))
}

#[test]
fn organize_dry_run_inventories_a_temp_corpus() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("obolargus-cli-bx-{stamp}"));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("02-25-26 BREP X - Distribution_M21944143.pdf"),
        b"fixture",
    )
    .unwrap();
    let output = cli()
        .args([
            "bx-wealth",
            "organize",
            "--corpus",
            root.to_str().unwrap(),
            "--dry-run",
        ])
        .output()
        .expect("run cli");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("scanned") || stdout.contains("planned"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scan_only_reports_classification_without_extracting() {
    if std::env::var("TEST_DATABASE_URL").is_err() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("obolargus-cli-scan-{stamp}"));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("02-25-26 BREP X - Distribution_M21944143.pdf"),
        b"fixture",
    )
    .unwrap();
    let database_url = std::env::var("TEST_DATABASE_URL").expect("test database");
    let output = cli()
        .args([
            "bx-wealth",
            "import",
            "--corpus",
            root.to_str().unwrap(),
            "--scan-only",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .expect("run cli");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("scan:"));
    assert!(stdout.contains("discovered=1"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bx_wealth_verbs_are_discoverable() {
    for verb in ["import", "datasets", "migrations", "verify"] {
        let output = cli()
            .args(["bx-wealth", verb, "--help"])
            .output()
            .expect("run cli");
        assert!(
            output.status.success(),
            "{verb} help failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let output = cli()
        .args(["bx-wealth", "migrations", "--help"])
        .output()
        .expect("run cli");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for verb in ["keygen", "generate", "apply", "verify", "list", "show"] {
        assert!(stdout.contains(verb), "missing migrations verb {verb}");
    }
}

fn reset_bx_final_data() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    rt.block_on(async {
        let pool = sqlx::PgPool::connect(&url).await.expect("test database");
        sqlx::query(
            "TRUNCATE bx_document_content, bx_document_links, bx_documents,
                      bx_distribution_withholdings, bx_distributions, bx_contributions,
                      bx_capital_calls, bx_valuation_snapshots, bx_investment_details,
                      bx_bx_equity_snapshots, bx_bx_equity_awards,
                      bx_bx_equity_vesting, bx_bx_equity_distributions,
                      bx_tax_line_items, bx_tax_records, bx_reconciliations,
                      bx_commitments, bx_forecasts, bx_exceptions,
                      bx_review_decisions, bx_staged_reconciliations,
                      bx_staged_records, bx_staged_documents, bx_staged_datasets,
                      bx_migration_files, bx_migration_sets, bx_import_run_documents,
                      bx_import_runs, _bx_wealth_seed_migrations CASCADE",
        )
        .execute(&pool)
        .await
        .expect("truncate BX records");
        sqlx::query(
            "DELETE FROM portfolios WHERE id IN (SELECT portfolio_id FROM bx_wealth_portfolios)",
        )
        .execute(&pool)
        .await
        .expect("delete BX portfolios");
        sqlx::query(
            "TRUNCATE bx_wealth_portfolios, bx_wealth_assets,
                      bx_approved_datasets, bx_funds CASCADE",
        )
        .execute(&pool)
        .await
        .expect("truncate BX reference tables");
    });
}

fn run_bx(args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let mut command = cli();
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run cli")
}

fn assert_ok(output: &std::process::Output) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn bx_wealth_dataset_and_migration_commands_round_trip() {
    if std::env::var("TEST_DATABASE_URL").is_err() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    reset_bx_final_data();
    let owner = format!("cli-coverage-{stamp}");
    let database_url = std::env::var("TEST_DATABASE_URL").expect("test database");
    let envs = [
        ("PRIMARY_OWNER_EMAIL", owner.as_str()),
        ("DATABASE_URL", database_url.as_str()),
    ];
    let root = std::env::temp_dir().join(format!("obolargus-cli-bx-{stamp}"));
    fs::create_dir_all(&root).unwrap();
    let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../obolargus_core/tests/fixtures/bx_wealth/organized");
    let expected: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fixture_dir.join("expected.json")).unwrap())
            .unwrap();
    for entry in fs::read_dir(&fixture_dir).unwrap() {
        let entry = entry.unwrap();
        if entry.path().extension().is_some_and(|ext| ext == "pdf") {
            fs::copy(entry.path(), root.join(entry.file_name())).unwrap();
        }
    }
    let corpus = root.to_str().unwrap();

    let organized = run_bx(
        &["bx-wealth", "organize", "--corpus", corpus, "--apply"],
        &envs,
    );
    assert_ok(&organized);
    let imported = run_bx(&["bx-wealth", "import", "--corpus", corpus], &envs);
    assert_ok(&imported);
    let stdout = String::from_utf8_lossy(&imported.stdout);
    for field in ["discovered", "extracted", "unreadable"] {
        let expected = expected[field].as_u64().expect("expected count");
        assert!(
            stdout.contains(&format!("{field}={expected}")),
            "expected {field}={expected} in {stdout}"
        );
    }
    let dataset_id = stdout
        .split("dataset=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("dataset id")
        .to_string();

    for args in [
        vec!["bx-wealth", "datasets", "list"],
        vec!["bx-wealth", "datasets", "show", dataset_id.as_str()],
        vec![
            "bx-wealth",
            "datasets",
            "decide",
            dataset_id.as_str(),
            "--subject-type",
            "portfolio",
            "--subject-key",
            "portfolio:test",
            "--decision",
            "defer",
            "--reason",
            "coverage",
        ],
        vec![
            "bx-wealth",
            "datasets",
            "approve",
            dataset_id.as_str(),
            "--override",
            "reconciliation:capital-call-2026-02-23",
        ],
    ] {
        let output = run_bx(&args, &envs);
        assert_ok(&output);
    }

    let identity = root.join("identity.agekey");
    let keygen = run_bx(
        &[
            "bx-wealth",
            "migrations",
            "keygen",
            "--out",
            identity.to_str().unwrap(),
        ],
        &envs,
    );
    assert_ok(&keygen);
    let keygen_out = String::from_utf8_lossy(&keygen.stdout).to_string();
    let recipient = keygen_out
        .split("recipient: ")
        .nth(1)
        .map(str::trim)
        .expect("recipient")
        .to_string();
    let package_root = root.join("package");
    let generated = run_bx(
        &[
            "bx-wealth",
            "migrations",
            "generate",
            "--dataset",
            dataset_id.as_str(),
            "--out",
            package_root.to_str().unwrap(),
            "--recipient",
            recipient.as_str(),
        ],
        &envs,
    );
    assert_ok(&generated);
    let generated_out = String::from_utf8_lossy(&generated.stdout);
    let version = generated_out
        .split("generated ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("package version")
        .to_string();
    let package = package_root.join(&version);

    let list = run_bx(&["bx-wealth", "migrations", "list"], &envs);
    assert_ok(&list);
    let verify = run_bx(
        &[
            "bx-wealth",
            "migrations",
            "verify",
            "--package",
            package.to_str().unwrap(),
            "--identity",
            identity.to_str().unwrap(),
        ],
        &envs,
    );
    assert_ok(&verify);
    let apply = run_bx(
        &[
            "bx-wealth",
            "migrations",
            "apply",
            "--package",
            package.to_str().unwrap(),
            "--identity",
            identity.to_str().unwrap(),
        ],
        &envs,
    );
    assert_ok(&apply);
    let applied = run_bx(
        &[
            "bx-wealth",
            "verify",
            "--dataset",
            dataset_id.as_str(),
            "--package",
            package.to_str().unwrap(),
        ],
        &envs,
    );
    assert_ok(&applied);
    let reapply = run_bx(
        &[
            "bx-wealth",
            "migrations",
            "apply",
            "--package",
            package.to_str().unwrap(),
            "--identity",
            identity.to_str().unwrap(),
        ],
        &envs,
    );
    assert_ok(&reapply);
    let show_missing = run_bx(&["bx-wealth", "migrations", "show", "not-a-uuid"], &envs);
    assert!(!show_missing.status.success());

    fs::write(
        root.join("2026-03-31 - Portfolio - YTD Distribution Summary - Q1 2026.pdf"),
        b"extra",
    )
    .unwrap();
    let second = run_bx(&["bx-wealth", "import", "--corpus", corpus], &envs);
    assert_ok(&second);
    let second_out = String::from_utf8_lossy(&second.stdout);
    let second_id = second_out
        .split("dataset=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("second dataset id")
        .to_string();
    let discarded = run_bx(
        &["bx-wealth", "datasets", "discard", second_id.as_str()],
        &envs,
    );
    assert_ok(&discarded);
    fs::remove_dir_all(root).unwrap();
}
