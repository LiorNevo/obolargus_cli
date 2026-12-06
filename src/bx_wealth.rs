//! `bx-wealth` CLI family: organize, import, review, and migrate the BX Wealth corpus.

use std::path::PathBuf;

use clap::{Args, Subcommand};

use obolargus_core::bin_helpers::run_migrations;
use obolargus_core::bx_wealth::id::BX_WEALTH_OWNER_SENTINEL;
use obolargus_core::bx_wealth::migrations::generate::generate_package;
use obolargus_core::bx_wealth::migrations::package;
use obolargus_core::bx_wealth::migrations::runner;
use obolargus_core::bx_wealth::migrations::verify;
use obolargus_core::bx_wealth::{import, organize, staging};
use sqlx::PgPool;

use crate::CliError;

/// Arguments for `obolargus-cli bx-wealth`.
#[derive(Debug, Args, Clone)]
pub struct BxWealthArgs {
    /// The nested verb.
    #[command(subcommand)]
    pub command: BxWealthCommand,
}

/// BX Wealth verbs.
#[derive(Debug, Subcommand, Clone)]
pub enum BxWealthCommand {
    /// Inventory, classify, and move the corpus into the canonical library.
    Organize {
        /// Corpus root. Defaults to `BX_WEALTH_CORPUS_DIR` or `BX Wealth`.
        #[arg(long)]
        corpus: Option<PathBuf>,
        /// Preview the tree and manifest without moving files.
        #[arg(long, conflicts_with = "apply")]
        dry_run: bool,
        /// Apply the planned moves.
        #[arg(long)]
        apply: bool,
    },
    /// Extract, reconcile, and stage an import dataset.
    Import {
        /// Corpus root. Defaults to `BX_WEALTH_CORPUS_DIR` or `BX Wealth`.
        #[arg(long)]
        corpus: Option<PathBuf>,
        /// Stop after inventory and classification.
        #[arg(long)]
        scan_only: bool,
        /// Resume a failed import run by id.
        #[arg(long)]
        resume: Option<String>,
    },
    /// Inspect, decide, approve, or discard staged datasets.
    Datasets {
        /// The nested verb.
        #[command(subcommand)]
        command: DatasetCommand,
    },
    /// Generate, apply, or verify the encrypted migration package.
    Migrations {
        /// The nested verb.
        #[command(subcommand)]
        command: MigrationCommand,
    },
    /// Verify a dataset or package.
    Verify {
        /// Dataset id.
        #[arg(long)]
        dataset: Option<String>,
        /// Package directory.
        #[arg(long)]
        package: Option<PathBuf>,
    },
}

/// Dataset verbs.
#[derive(Debug, Subcommand, Clone)]
pub enum DatasetCommand {
    /// List datasets.
    List {
        /// Optional status filter.
        #[arg(long)]
        status: Option<String>,
    },
    /// Show one dataset.
    Show {
        /// Dataset id.
        dataset_id: String,
    },
    /// Record an approve/exclude/defer decision.
    Decide {
        /// Dataset id.
        dataset_id: String,
        /// Subject type.
        #[arg(long)]
        subject_type: String,
        /// Subject key.
        #[arg(long)]
        subject_key: String,
        /// Decision.
        #[arg(long)]
        decision: String,
        /// Reason.
        #[arg(long)]
        reason: String,
    },
    /// Approve a dataset.
    Approve {
        /// Dataset id.
        dataset_id: String,
        /// Expected version.
        #[arg(long)]
        expected_version: Option<i32>,
        /// Exception id to override. Repeatable.
        #[arg(long = "override")]
        overrides: Vec<String>,
    },
    /// Discard a draft dataset.
    Discard {
        /// Dataset id.
        dataset_id: String,
    },
}

/// Migration verbs.
#[derive(Debug, Subcommand, Clone)]
pub enum MigrationCommand {
    /// Generate an age identity and print the recipient.
    Keygen {
        /// Identity output path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Generate a seed package from an approved dataset.
    Generate {
        /// Dataset id.
        #[arg(long)]
        dataset: String,
        /// Output directory.
        #[arg(long)]
        out: Option<PathBuf>,
        /// age recipient public key.
        #[arg(long)]
        recipient: String,
    },
    /// List migration sets.
    List,
    /// Show one migration set.
    Show {
        /// Migration set id.
        migration_set_id: String,
    },
    /// Apply a package to the database.
    Apply {
        /// Package directory.
        #[arg(long)]
        package: PathBuf,
        /// age identity file.
        #[arg(long)]
        identity: PathBuf,
    },
    /// Verify a package or an applied set.
    Verify {
        /// Package directory.
        #[arg(long)]
        package: PathBuf,
        /// age identity file.
        #[arg(long)]
        identity: Option<PathBuf>,
    },
}

/// Runs the BX Wealth CLI family.
pub fn run(args: BxWealthArgs) -> Result<(), CliError> {
    match args.command {
        BxWealthCommand::Organize {
            corpus,
            dry_run,
            apply,
        } => organize_command(corpus, dry_run, apply),
        BxWealthCommand::Import {
            corpus,
            scan_only,
            resume,
        } => import_command(corpus, scan_only, resume),
        BxWealthCommand::Datasets { command } => datasets_command(command),
        BxWealthCommand::Migrations { command } => migrations_command(command),
        BxWealthCommand::Verify { dataset, package } => verify_command(dataset, package),
    }
}

fn organize_command(corpus: Option<PathBuf>, dry_run: bool, apply: bool) -> Result<(), CliError> {
    let root = resolve_corpus(corpus);
    let apply = apply && !dry_run;
    let (manifest, report) = organize::organize(&root, apply)
        .map_err(|error| CliError::infrastructure(error.to_string()))?;
    println!(
        "{} {} files ({} planned, {} moved, {} skipped, {} review)",
        if apply { "organized" } else { "scanned" },
        report.discovered,
        report.planned,
        report.moved,
        report.skipped,
        report.review
    );
    println!("manifest: {}", root.join("index/documents.json").display());
    println!("fingerprint: {}", manifest.corpus_fingerprint);
    if !report.errors.is_empty() {
        for error in &report.errors {
            eprintln!("error: {error}");
        }
        return Err(CliError::infrastructure(format!(
            "{} organization errors",
            report.errors.len()
        )));
    }
    Ok(())
}

fn runtime() -> Result<tokio::runtime::Runtime, CliError> {
    tokio::runtime::Runtime::new().map_err(|error| CliError::infrastructure(error.to_string()))
}

fn database_url() -> Result<String, CliError> {
    std::env::var("DATABASE_URL")
        .map_err(|_| CliError::usage("DATABASE_URL is required for this command"))
}

fn owner_id() -> String {
    std::env::var("PRIMARY_OWNER_EMAIL").unwrap_or_else(|_| "dev-user".to_string())
}

fn connect_and_migrate(rt: &tokio::runtime::Runtime) -> Result<PgPool, CliError> {
    let url = database_url()?;
    rt.block_on(async move {
        let pool = PgPool::connect(&url)
            .await
            .map_err(|error| CliError::infrastructure(error.to_string()))?;
        run_migrations(&pool)
            .await
            .map_err(|error| CliError::infrastructure(error.to_string()))?;
        Ok(pool)
    })
}

fn import_command(
    corpus: Option<PathBuf>,
    scan_only: bool,
    resume: Option<String>,
) -> Result<(), CliError> {
    let root = resolve_corpus(corpus);
    let rt = runtime()?;
    let pool = connect_and_migrate(&rt)?;
    let owner = owner_id();
    if scan_only {
        let summary = rt
            .block_on(import::scan_corpus(&pool, &owner, &root))
            .map_err(|error| CliError::infrastructure(error.to_string()))?;
        println!(
            "scan: run={} discovered={} classified={} unclassified={}",
            summary.run_id, summary.discovered, summary.classified, summary.unclassified
        );
        return Ok(());
    }
    let summary = if let Some(run_id) = resume {
        let run_id: uuid::Uuid = run_id
            .parse()
            .map_err(|_| CliError::usage("invalid run id"))?;
        rt.block_on(import::import_corpus_with_run(&pool, &owner, &root, run_id))
            .map_err(|error| CliError::infrastructure(error.to_string()))?
    } else {
        rt.block_on(import::import_corpus(&pool, &owner, &root))
            .map_err(|error| CliError::infrastructure(error.to_string()))?
    };
    println!(
        "import {:?}: run={} dataset={} discovered={} extracted={} unreadable={}",
        summary.outcome,
        summary.run_id,
        summary.dataset_id,
        summary.counts.discovered,
        summary.counts.extracted,
        summary.counts.unreadable
    );
    Ok(())
}

fn datasets_command(command: DatasetCommand) -> Result<(), CliError> {
    let rt = runtime()?;
    let pool = connect_and_migrate(&rt)?;
    let owner = owner_id();
    match command {
        DatasetCommand::List { status } => {
            let datasets = rt
                .block_on(staging::list_staged_datasets(
                    &pool,
                    &owner,
                    status.as_deref(),
                ))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            for dataset in datasets {
                println!(
                    "{} v{} {} corpus={}",
                    dataset.id, dataset.version, dataset.status, dataset.corpus_fingerprint
                );
            }
            Ok(())
        }
        DatasetCommand::Show { dataset_id } => {
            let id = dataset_id
                .parse()
                .map_err(|_| CliError::usage("invalid dataset id"))?;
            let dataset = rt
                .block_on(staging::get_staged_dataset(&pool, id))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            let documents = rt
                .block_on(staging::list_staged_documents(&pool, id))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            let records = rt
                .block_on(staging::list_staged_records(&pool, id))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!(
                "dataset {} v{} {} documents={} records={}",
                dataset.id,
                dataset.version,
                dataset.status,
                documents.len(),
                records.len()
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&dataset.record_counts).unwrap_or_default()
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&dataset.totals).unwrap_or_default()
            );
            Ok(())
        }
        DatasetCommand::Decide {
            dataset_id,
            subject_type,
            subject_key,
            decision,
            reason,
        } => {
            let id = dataset_id
                .parse()
                .map_err(|_| CliError::usage("invalid dataset id"))?;
            rt.block_on(staging::insert_review_decision(
                &pool,
                id,
                &staging::NewReviewDecision {
                    subject_type,
                    subject_key,
                    decision,
                    reason,
                    decided_by: owner,
                },
            ))
            .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!("decision recorded");
            Ok(())
        }
        DatasetCommand::Approve {
            dataset_id,
            expected_version,
            overrides,
        } => {
            let id = dataset_id
                .parse()
                .map_err(|_| CliError::usage("invalid dataset id"))?;
            rt.block_on(staging::approve_dataset_with_overrides(
                &pool,
                id,
                &owner,
                expected_version,
                &overrides,
            ))
            .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!("dataset approved");
            Ok(())
        }
        DatasetCommand::Discard { dataset_id } => {
            let id = dataset_id
                .parse()
                .map_err(|_| CliError::usage("invalid dataset id"))?;
            rt.block_on(staging::discard_dataset(&pool, id))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!("dataset discarded");
            Ok(())
        }
    }
}

fn migrations_command(command: MigrationCommand) -> Result<(), CliError> {
    match command {
        MigrationCommand::Keygen { out } => {
            let (identity, recipient) = package::keygen();
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| CliError::infrastructure(error.to_string()))?;
            }
            std::fs::write(&out, identity)
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o600))
                    .map_err(|error| CliError::infrastructure(error.to_string()))?;
            }
            println!("identity: {}", out.display());
            println!("recipient: {recipient}");
            Ok(())
        }
        MigrationCommand::Generate {
            dataset,
            out,
            recipient,
        } => {
            let dataset_id = dataset
                .parse()
                .map_err(|_| CliError::usage("invalid dataset id"))?;
            let out = out
                .or_else(|| std::env::var_os("BX_WEALTH_PACKAGE_DIR").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("bx_wealth_migrations"));
            let version = format!("bxw-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S"));
            let rt = runtime()?;
            let pool = connect_and_migrate(&rt)?;
            let manifest = rt
                .block_on(generate_package(
                    &pool, dataset_id, &out, &recipient, &version,
                ))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!(
                "generated {} with {} files and {} documents",
                manifest.package_version,
                manifest.files.len(),
                manifest.documents.len()
            );
            Ok(())
        }
        MigrationCommand::List => {
            let rt = runtime()?;
            let pool = connect_and_migrate(&rt)?;
            let owner = BX_WEALTH_OWNER_SENTINEL.to_string();
            let rows: Vec<(String, String, String, String)> = rt
                .block_on(async {
                    sqlx::query_as(
                        "SELECT package_version, schema_version, status, corpus_fingerprint
                         FROM bx_migration_sets WHERE owner_id = $1
                         ORDER BY generated_at DESC",
                    )
                    .bind(owner)
                    .fetch_all(&pool)
                    .await
                })
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            for (package, schema, status, fingerprint) in rows {
                println!("{package} schema={schema} {status} corpus={fingerprint}");
            }
            Ok(())
        }
        MigrationCommand::Show { migration_set_id } => {
            let id: uuid::Uuid = migration_set_id
                .parse()
                .map_err(|_| CliError::usage("invalid migration set id"))?;
            let rt = runtime()?;
            let pool = connect_and_migrate(&rt)?;
            let set: Option<(String, String, String, serde_json::Value)> = rt
                .block_on(async {
                    sqlx::query_as(
                        "SELECT package_version, schema_version, status, manifest
                         FROM bx_migration_sets WHERE id = $1 AND owner_id = $2",
                    )
                    .bind(id)
                    .bind(BX_WEALTH_OWNER_SENTINEL)
                    .fetch_optional(&pool)
                    .await
                })
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            let Some((package, schema, status, manifest)) = set else {
                return Err(CliError::usage("migration set not found"));
            };
            println!("{package} schema={schema} {status}");
            let files: Vec<(i32, String, String, String)> = rt
                .block_on(async {
                    sqlx::query_as(
                        "SELECT ordinal, kind, relative_path, status
                         FROM bx_migration_files WHERE migration_set_id = $1
                         ORDER BY ordinal",
                    )
                    .bind(id)
                    .fetch_all(&pool)
                    .await
                })
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            for (ordinal, kind, path, status) in files {
                println!("  {ordinal:>4} {kind:<6} {status:<8} {path}");
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&manifest["totals"]).unwrap_or_default()
            );
            Ok(())
        }
        MigrationCommand::Apply { package, identity } => {
            let rt = runtime()?;
            let pool = connect_and_migrate(&rt)?;
            let summary = rt
                .block_on(runner::apply_package(&pool, &package, &identity))
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!(
                "applied {} ({} applied, {} skipped)",
                summary.package_version, summary.applied, summary.skipped
            );
            Ok(())
        }
        MigrationCommand::Verify { package, identity } => {
            let identity = identity.ok_or_else(|| CliError::usage("--identity is required"))?;
            let count = runner::verify_package_hashes(&package, &identity)
                .map_err(|error| CliError::infrastructure(error.to_string()))?;
            println!("verified {count} package files");
            Ok(())
        }
    }
}

fn verify_command(dataset: Option<String>, package: Option<PathBuf>) -> Result<(), CliError> {
    let rt = runtime()?;
    let pool = connect_and_migrate(&rt)?;
    let Some(dataset) = dataset else {
        return Err(CliError::usage("--dataset is required without a package"));
    };
    let dataset_id = dataset
        .parse()
        .map_err(|_| CliError::usage("invalid dataset id"))?;
    let summary = rt
        .block_on(verify::verify_dataset(
            &pool,
            dataset_id,
            package.as_deref(),
            None,
        ))
        .map_err(|error| CliError::infrastructure(error.to_string()))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    );
    Ok(())
}

fn resolve_corpus(corpus: Option<PathBuf>) -> PathBuf {
    corpus
        .or_else(|| std::env::var_os("BX_WEALTH_CORPUS_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("BX Wealth"))
}
