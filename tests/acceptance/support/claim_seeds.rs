use super::*;

// -----------------------------------------------------------------------------
// owner-only-signing (step 02-06, ruling F4): repo authority for shipped suites
// -----------------------------------------------------------------------------

/// GIVEN (owner-only-signing, ADR-087 RepoListed): the repo a
/// `github:<owner>/<repo>` subject names lists this env's DID in its
/// `.github/openlore-authority` file, and the env re-checked it with the REAL
/// `openlore authority verify --subject <subject>` verb at `now` (the
/// subprocess clock; `None` = the real clock, matching the later signing
/// run). The check is Attested (repo-listed) and dated at the signing clock,
/// so a `claim add` about the repo would pass the repo gate (02-07): attested
/// and at most 7 days old. GitHub is a fake serving only that repo (owned by
/// an organization, so the listing — never ownership — is the grant). Any
/// other subject (not `github:`, a person, malformed) needs no repo
/// authority and is left alone.
pub fn seed_repo_authority(env: &TestEnv, subject: &str, now: Option<&str>) {
    let Some((owner, name)) = repo_of_github_subject(subject) else {
        return;
    };
    let owner_id = seeded_owner_id(owner);
    let github = openlore_test_support::FakeGithubAccounts::start(vec![
        openlore_test_support::GithubAccount::new(owner, owner_id)
            .organization()
            .repo(openlore_test_support::GithubRepo::owned(name)),
    ]);
    github.set_authority_file(
        owner,
        name,
        Some(openlore_test_support::AuthorityFile::Lists(format!(
            "# OpenLore signers for this repo\n{}\n",
            env.identity.author_did()
        ))),
    );
    let outcome = people::openlore_with(
        env,
        &["authority", "verify", "--subject", subject],
        people::Invocation {
            github_base: Some(github.base_url()),
            now,
            ..Default::default()
        },
    );
    assert_eq!(
        outcome.status, 0,
        "precondition: `authority verify --subject {subject}` must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );
}

/// [`seed_repo_authority`] for every distinct subject in `subjects`.
pub fn seed_repo_authority_for_all<'a>(
    env: &TestEnv,
    subjects: impl IntoIterator<Item = &'a str>,
    now: Option<&str>,
) {
    let mut seen: Vec<String> = Vec::new();
    for subject in subjects {
        let key = subject.to_lowercase();
        if !seen.contains(&key) {
            seed_repo_authority(env, subject, now);
            seen.push(key);
        }
    }
}

/// Given every repo the local store's claims are about lists its claim
/// authors (own and pulled; plus the local user) in its authority file, and
/// the reader re-checked authority — so each `github:` repo claim is
/// repo-listed and weighs (owner-only-signing slice 3, ADR-086 §8: only
/// attested `github:` assertions weigh). One fake GitHub, one `authority
/// verify` run.
pub fn given_every_repo_lists_its_claim_authors(env: &TestEnv) {
    use std::collections::{BTreeMap, BTreeSet};
    let own = env.identity.author_did().to_string();
    let authored: Vec<(String, String)> = {
        let conn = duckdb::Connection::open(env.duckdb_path()).expect("open the store");
        let mut stmt = conn
            .prepare(
                "SELECT subject, author_did FROM claims \
                 UNION ALL SELECT subject, author_did FROM peer_claims",
            )
            .expect("prepare the authors read");
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .expect("read the authors");
        rows.map(|row| row.expect("decode an author row")).collect()
    };
    let mut listed: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for (subject, author) in &authored {
        if let Some(repo) = repo_of_github_subject(subject) {
            let bare = author.split('#').next().unwrap_or(author);
            listed.entry(repo).or_default().insert(bare);
        }
    }
    if listed.is_empty() {
        return;
    }
    let mut owners: BTreeMap<&str, openlore_test_support::GithubAccount> = BTreeMap::new();
    for (owner, name) in listed.keys() {
        let account = owners.remove(owner).unwrap_or_else(|| {
            openlore_test_support::GithubAccount::new(owner, seeded_owner_id(owner)).organization()
        });
        owners.insert(
            owner,
            account.repo(openlore_test_support::GithubRepo::owned(name)),
        );
    }
    let github = openlore_test_support::FakeGithubAccounts::start(owners.into_values().collect());
    for ((owner, name), authors) in &listed {
        let dids: BTreeSet<&str> = authors.iter().copied().chain([own.as_str()]).collect();
        github.set_authority_file(
            owner,
            name,
            Some(openlore_test_support::AuthorityFile::Lists(format!(
                "# OpenLore signers for this repo\n{}\n",
                dids.into_iter().collect::<Vec<_>>().join("\n")
            ))),
        );
    }
    let outcome = people::openlore_with(
        env,
        &["authority", "verify"],
        people::Invocation {
            github_base: Some(github.base_url()),
            ..Default::default()
        },
    );
    assert_eq!(
        outcome.status, 0,
        "precondition: `authority verify` must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );
}

/// The fake GitHub id the seeds give a repo owner (stable per login).
pub(crate) fn seeded_owner_id(owner: &str) -> u64 {
    7_000_000
        + owner
            .bytes()
            .fold(0_u64, |acc, byte| (acc * 31 + u64::from(byte)) % 1_000_000)
}

/// `(owner, repo)` when `subject` is `github:<owner>/<repo>`.
pub(crate) fn repo_of_github_subject(subject: &str) -> Option<(&str, &str)> {
    let (scheme, path) = subject.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("github") {
        return None;
    }
    let (owner, name) = path.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some((owner, name))
}

/// Seed `count` of the operator's OWN signed claims into the env's REAL slice-01
/// `claims` table through the PRODUCTION write path — the `openlore claim add`
/// verb (Pillar 3: the production composition root, the SAME store the viewer
/// reads, BR-VIEW-4). The walking skeleton (V-1) seeds via this real verb so the
/// rows the viewer renders are produced by production code, not hand-inserted.
///
/// SCAFFOLD: true (slice-06) — DELIVER drives `run_openlore` with `claim add`
/// (+ the chained sign/publish prompts as the existing claim scenarios do) so
/// `count` real signed rows land in the REAL DuckDB the viewer then opens.
pub fn seed_own_claims_via_cli(env: &TestEnv, count: usize) {
    // Drive the PRODUCTION `openlore claim add` write path `count` times so
    // `count` real signed rows land in the env's REAL slice-01 `claims` table —
    // the SAME store `openlore ui` opens (BR-VIEW-4, Pillar 3). Each claim gets a
    // DISTINCT subject (`owner/repo-{i}`) so the rows are distinct records (no CID
    // aliasing) and their CIDs differ — making the deterministic page boundaries
    // (`ORDER BY composed_at DESC, cid ASC`) observable across requests
    // (AC-004.3). A fixed predicate/object/confidence keeps every other field
    // stable so only the subject/CID vary. Reuses `seed_own_claim_with_evidence`'s
    // mechanism (the production `claim add` subprocess) in a tight loop — slow at
    // 312, but the only path that honors BR-VIEW-4.
    for i in 0..count {
        let subject = format!("owner/repo-{i:04}");
        seed_own_claim_with_evidence(
            env,
            &subject,
            "is-maintained-by",
            "The Maintainers",
            0.90,
            &[],
        );
    }
}

impl TestEnv {
    /// An initialized env holding `count` own claims seeded by
    /// [`seed_own_claims_via_cli`], the production `claim add` path (BR-VIEW-4).
    ///
    /// Seeding 312 claims spawns `openlore` 312 times (~97 s on CI). The first
    /// test that needs a given `count` seeds a template home once; every test
    /// then gets its own copy, so tests still share no state. The template is
    /// keyed by the `openlore` binary's size and mtime, so a rebuilt binary seeds
    /// a new one. A file lock makes concurrent test processes seed it only once.
    /// The identity is the fixed [`FakeIdentity::jeff`], and the home holds no
    /// absolute path (home and PDS endpoint reach the binary as env vars), so a
    /// copied home is the same store `initialized()` + seeding would give.
    pub fn with_own_claims(count: usize) -> Self {
        let bin = assert_cmd::cargo::cargo_bin("openlore");
        let meta = std::fs::metadata(&bin)
            .unwrap_or_else(|e| panic!("stat openlore at {}: {e}", bin.display()));
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let prefix = format!("own-claims-{count}-");
        let key = format!("{prefix}{}-{mtime}", meta.len());
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("seeded-homes");
        std::fs::create_dir_all(&root).expect("create seeded-homes dir");
        let template = root.join(&key);

        let lock = std::fs::File::create(root.join(format!("{prefix}lock")))
            .expect("create seed lock file");
        lock.lock().expect("lock seeded home");
        if !template.exists() {
            prune_stale_templates(&root, &prefix);
            let seeded = Self::initialized();
            seed_own_claims_via_cli(&seeded, count);
            let staging = root.join(format!("{key}.staging"));
            let _ = std::fs::remove_dir_all(&staging);
            copy_tree(&seeded.home, &staging);
            std::fs::rename(&staging, &template).expect("publish seeded home");
        }
        let env = Self::fresh();
        copy_tree(&template, &env.home);
        drop(lock);
        env
    }
}

/// Remove older templates with `prefix` (from earlier binaries).
pub(crate) fn prune_stale_templates(root: &Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(prefix) && entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Copy the directory tree `from` into `to` (created if absent).
pub(crate) fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap_or_else(|e| panic!("create {}: {e}", to.display()));
    for entry in std::fs::read_dir(from).unwrap_or_else(|e| panic!("read {}: {e}", from.display()))
    {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target)
                .unwrap_or_else(|e| panic!("copy {}: {e}", entry.path().display()));
        }
    }
}

/// Seed ONE specific own claim (subject/predicate/object/confidence + optional
/// evidence URLs) into the REAL `claims` table via the production `claim add`
/// path, returning its CID (for the `/claims/{cid}` detail scenarios). The CID is
/// read back from the `claim add` stdout (the `published_cid_from_stdout` shape).
///
/// SCAFFOLD: true (slice-06).
pub fn seed_own_claim_with_evidence(
    env: &TestEnv,
    subject: &str,
    predicate: &str,
    object: &str,
    confidence: f64,
    evidence_urls: &[&str],
) -> String {
    // Drive the PRODUCTION `openlore claim add` write path (Pillar 3 — the SAME
    // store `openlore ui` reads, BR-VIEW-4). Build the arg vector with one
    // `--evidence <url>` per URL (clap `Vec<String>`). A single `\n` on stdin
    // confirms the SIGN prompt (Enter); EOF after that DECLINES the publish
    // prompt — we want the claim signed + persisted locally, NOT published to
    // the PDS (the viewer reads the local store; publication is irrelevant to
    // V-1 and avoids depending on the fake-PDS round-trip).
    let confidence_str = format!("{confidence}");
    let mut args: Vec<&str> = vec![
        "claim",
        "add",
        "--subject",
        subject,
        "--predicate",
        predicate,
        "--object",
        object,
        "--confidence",
        &confidence_str,
    ];
    for url in evidence_urls {
        args.push("--evidence");
        args.push(url);
    }

    seed_repo_authority(env, subject, None);
    let outcome = run_openlore_with_stdin(env, &args, "\n");
    if outcome.status != 0 {
        panic!(
            "seed_own_claim_with_evidence: `openlore claim add` failed (exit {}). \
             stdout: {} stderr: {}",
            outcome.status, outcome.stdout, outcome.stderr
        );
    }
    // `claim add` prints `Computing claim CID <cid>` once the user confirms the
    // sign prompt. Recover the CID from that line so the `/claims/{cid}` detail
    // scenarios can address the exact record without hard-coding a CID.
    signed_cid_from_stdout(&outcome.stdout)
}

/// Recover the signed claim's CID from the `claim add` stdout. The verb prints
/// `Computing claim CID <cid>` after the sign prompt is confirmed (before the
/// publish prompt), so the CID is recoverable even when the claim is NOT
/// published (the V-1 seed path declines publish). Distinct from
/// [`published_cid_from_stdout`], which parses the post-PUBLISH success block.
pub fn signed_cid_from_stdout(stdout: &str) -> String {
    // The sign prompt is written WITHOUT a trailing newline, so the
    // `Computing claim CID <cid>` text shares a line with the prompt:
    // `Press Enter to sign locally (...): Computing claim CID bafy...`.
    // Find the marker anywhere in the line and take the first whitespace-
    // delimited token after it as the CID.
    const MARKER: &str = "Computing claim CID ";
    for line in stdout.lines() {
        if let Some(pos) = line.find(MARKER) {
            let rest = &line[pos + MARKER.len()..];
            if let Some(cid) = rest.split_whitespace().next() {
                return cid.to_string();
            }
        }
    }
    panic!(
        "could not find a 'Computing claim CID <cid>' line in stdout to recover \
         the signed CID; \n--- stdout ---\n{stdout}"
    );
}

/// Seed `count` peer claims (federated from `peer_did`) into the env's REAL
/// slice-03 `peer_claims` table through the PRODUCTION federation path — the
/// `openlore peer pull` verb against a `PeerPds` double (the SAME store the viewer
/// reads). Used by the peer-claims view + pagination scenarios (US-VIEW-003/004).
///
/// SCAFFOLD: true (slice-06) — DELIVER reuses the slice-03 `run_openlore_pull` +
/// `PeerPds` seam (the established federation write path) so `count` real
/// `peer_claims` rows (carrying `author_did` + `fetched_from_pds`) land in the
/// REAL DuckDB the viewer opens.
pub fn seed_peer_claims_via_pull(env: &TestEnv, peer_did: &str, count: usize) {
    // Drive the PRODUCTION slice-03 federation write path: build `count`
    // verifiable wire records for `peer_did`, `peer add` (subscribe), then
    // `peer pull`. The pull pipeline verifies each record, recomputes its CID,
    // and persists a `peer_claims` row (author_did + fetched_from_pds) into the
    // env's REAL DuckDB — the SAME store `openlore ui` opens (BR-VIEW-4). The
    // pull completes synchronously before this returns, so the returned
    // SeededGraph (which owns the live PeerPds doubles) can be dropped here: the
    // rows are already persisted; the viewer reads them from the store, not the
    // PDS.
    //
    // Each peer claim gets a distinct subject so the `count` rows are distinct
    // records (no CID aliasing) and a fixed confidence the renderer shows
    // verbatim. The peer's Ed25519 seed is derived from `peer_did` so repeated
    // calls with different DIDs cross-verify against distinct keys.
    let triples: Vec<(String, String, f64)> = (0..count)
        .map(|i| {
            (
                format!("github:peer/{peer_did}-{i}"),
                format!("org.openlore.philosophy.peer-{i}"),
                0.70,
            )
        })
        .collect();
    let triple_refs: Vec<(&str, &str, f64)> = triples
        .iter()
        .map(|(s, o, c)| (s.as_str(), o.as_str(), *c))
        .collect();

    let mut seed = [0u8; 32];
    for (slot, byte) in seed.iter_mut().zip(peer_did.bytes()) {
        *slot = byte;
    }
    // Avoid an all-zero seed colliding with the local identity's key material.
    seed[31] = seed[31].wrapping_add(1);

    let peers = [SeedPeer {
        peer_did,
        seed,
        triples: &triple_refs,
    }];
    // The SeededGraph is dropped at end of scope — the pull already persisted the
    // rows, so the PeerPds doubles are no longer needed for the viewer read.
    let _graph = seed_peer_authored_graph(env, &peers);
}

/// Seed ONE peer_claims row whose origin (`author_did`) is BLANK/absent — a
/// DEFENSIVE fixture that bypasses the slice-03 schema CHECK (which makes
/// `author_did` non-empty) to exercise the viewer's "unknown" render path
/// (US-VIEW-003 boundary / AC-003.3). The row must still RENDER (labeled
/// "unknown"), never be dropped. Test-support is the only place raw SQL +
/// CHECK-bypass is acceptable; production federation goes through `peer pull`.
///
/// SCAFFOLD: true (slice-06) — DELIVER inserts a `peer_claims` row with a blank
/// origin via raw SQL (bypassing the production write path so the defensive
/// render branch is reachable), into the env's REAL DuckDB the viewer opens.
pub fn seed_peer_claim_with_blank_origin(env: &TestEnv) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} to seed a blank-origin peer_claims row: {err}",
            db_path.display()
        )
    });

    // The slice-03 schema makes `author_did` non-empty (`NOT NULL` +
    // `CHECK (author_did <> '')`), so a blank origin cannot be inserted while
    // that CHECK stands. To exercise the viewer's DEFENSIVE "unknown" render
    // path we must inject data that BYPASSES the CHECK — exactly the data that
    // predates/bypasses the constraint. DuckDB's CHECK constraints here are
    // unnamed, so they cannot be dropped by name; instead we rename the table
    // aside, recreate it WITHOUT the `author_did` CHECK (keeping every other
    // column + constraint the viewer reads), copy any existing rows back, and
    // drop the staging table. Everything that DEPENDS on `peer_claims` blocks
    // the rename and must be dropped first, then recreated: the three indexes
    // (`idx_peer_claims_*`) and the two FK tables (`peer_claim_references`,
    // `peer_claim_evidence`) that reference `peer_claims (cid)`. A
    // freshly-initialized env has none of these rows yet, so recreating the
    // dependent tables empty preserves the schema the viewer reads. Test-support
    // is the only place raw SQL + CHECK-bypass is acceptable; production
    // federation goes through `peer pull`.
    conn.execute_batch(
        "DROP INDEX IF EXISTS idx_peer_claims_author;
         DROP INDEX IF EXISTS idx_peer_claims_subject;
         DROP INDEX IF EXISTS idx_peer_claims_composed_at;
         DROP TABLE IF EXISTS peer_claim_references;
         DROP TABLE IF EXISTS peer_claim_evidence;
         ALTER TABLE peer_claims RENAME TO peer_claims_check_bypass;
         CREATE TABLE peer_claims (
             cid                 VARCHAR PRIMARY KEY,
             author_did          VARCHAR NOT NULL,
             subject             VARCHAR NOT NULL,
             predicate           VARCHAR NOT NULL,
             object              VARCHAR NOT NULL,
             confidence          DOUBLE  NOT NULL CHECK (confidence >= 0.0 AND confidence <= 1.0),
             composed_at         TIMESTAMP NOT NULL,
             fetched_at          TIMESTAMP NOT NULL,
             fetched_from_pds    VARCHAR NOT NULL,
             signed_record_path  VARCHAR NOT NULL,
             provenance          VARCHAR DEFAULT 'app-signed',
             CHECK (cid <> '')
         );
         INSERT INTO peer_claims SELECT * FROM peer_claims_check_bypass;
         DROP TABLE peer_claims_check_bypass;
         CREATE INDEX IF NOT EXISTS idx_peer_claims_author       ON peer_claims (author_did);
         CREATE INDEX IF NOT EXISTS idx_peer_claims_subject      ON peer_claims (subject);
         CREATE INDEX IF NOT EXISTS idx_peer_claims_composed_at  ON peer_claims (composed_at);
         CREATE TABLE peer_claim_references (
             referencing_cid     VARCHAR NOT NULL,
             referenced_cid      VARCHAR NOT NULL,
             ref_type            VARCHAR NOT NULL CHECK (ref_type IN ('retracts','corrects','counters','supersedes')),
             PRIMARY KEY (referencing_cid, referenced_cid, ref_type),
             FOREIGN KEY (referencing_cid) REFERENCES peer_claims (cid)
         );
         CREATE INDEX IF NOT EXISTS idx_peer_claim_refs_referenced ON peer_claim_references (referenced_cid);
         CREATE TABLE peer_claim_evidence (
             cid         VARCHAR NOT NULL,
             evidence    VARCHAR NOT NULL,
             ordinal     INTEGER NOT NULL,
             PRIMARY KEY (cid, ordinal),
             FOREIGN KEY (cid) REFERENCES peer_claims (cid)
         );",
    )
    .unwrap_or_else(|err| {
        panic!("drop the peer_claims author_did CHECK to seed a blank-origin row: {err}")
    });

    // Now insert ONE row whose origin (`author_did`) is the empty string — the
    // adapter maps `author_did == ""` to `PeerOrigin::Unknown` (defensive),
    // never dropping the row. Every OTHER field is populated normally so the
    // row renders in full (AC-003.3 #3).
    conn.execute(
        "INSERT INTO peer_claims \
            (cid, author_did, subject, predicate, object, confidence, \
             composed_at, fetched_at, fetched_from_pds, signed_record_path) \
         VALUES (?, '', ?, ?, ?, ?, now(), now(), ?, ?)",
        duckdb::params![
            "bafyblankorigin0",
            "github:peer/orphan-repo",
            "endorses",
            "an-unattributed-object",
            0.7_f64,
            "https://peer.example/pds",
            "peer_claims/blank-origin/bafyblankorigin0.json",
        ],
    )
    .unwrap_or_else(|err| panic!("seed blank-origin peer_claims row: {err}"));
}

/// The two port-exposed slot NAMES that make up the I-VIEW-1 read-only
/// universe (`viewer_is_read_only`). Kept as one source of truth so `capture`
/// and the `universe` set never drift (Mandate 8 — observable count names,
/// never an internal adapter field).
pub const STORE_SLOT_CLAIMS: &str = "claims.row_count";
pub const STORE_SLOT_PEER_CLAIMS: &str = "peer_claims.row_count";

/// Capture the read-only universe: the row counts of BOTH persisted tables
/// (`claims` + `peer_claims`) in the env's REAL DuckDB. Port-exposed observable
/// names (`claims.row_count`, `peer_claims.row_count`) — NEVER an internal
/// adapter struct field (Mandate 8). The `viewer_is_read_only` gold test snapshots
/// this BEFORE and AFTER exercising every route (incl. POST /scrape) and asserts
/// the delta is all-`unchanged` via `assert_state_delta`.
///
/// SCAFFOLD: true (slice-06) — DELIVER reads `SELECT COUNT(*)` from `claims` and
/// `peer_claims` (test-support is the only place raw SQL is acceptable; the
/// VIEWER goes through the read-only `StoreReadPort`) into the universe HashMap.
pub fn capture_store_row_count_universe(env: &TestEnv) -> std::collections::HashMap<String, u64> {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for read-only universe capture: {err}",
            db_path.display()
        )
    });

    let count_of = |table: &str| -> u64 {
        let total: i64 = conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or_else(|err| panic!("query {table} row_count for read-only universe: {err}"));
        total.max(0) as u64
    };

    let mut universe = std::collections::HashMap::new();
    universe.insert(STORE_SLOT_CLAIMS.to_string(), count_of("claims"));
    universe.insert(STORE_SLOT_PEER_CLAIMS.to_string(), count_of("peer_claims"));
    universe
}

/// Universe-bound read-only assertion (Mandate 8): the persisted-store row counts
/// (`claims.row_count` + `peer_claims.row_count`) are UNCHANGED after exercising
/// every viewer route incl. POST /scrape (I-VIEW-1 read-only; gold test
/// `viewer_is_read_only`). Built on the project `state_delta` port — the universe
/// is the two port-exposed counts, each expected `unchanged()`.
///
/// SCAFFOLD: true (slice-06).
pub fn assert_store_read_only(
    before: &std::collections::HashMap<String, u64>,
    after: &std::collections::HashMap<String, u64>,
) {
    // The universe is the two port-exposed counts; every slot is implicit-
    // unchanged (an EMPTY `Delta` → `assert_state_delta` pins each to byte-
    // equality). Any row-count change is an UNSHIPPABLE read-only breach
    // (I-VIEW-1).
    let universe: std::collections::HashSet<String> = [STORE_SLOT_CLAIMS, STORE_SLOT_PEER_CLAIMS]
        .into_iter()
        .map(String::from)
        .collect();

    let expected = state_delta::Delta::new();

    state_delta::assert_state_delta(before, after, &universe, &expected);
}
