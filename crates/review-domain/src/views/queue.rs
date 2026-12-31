//! The signed-in review queue, its cards, the edit form and the scan
//! status (US-BRA-003/005/006, ADR-076).

use maud::{html, Markup};
use review_ports::{
    AccountCheckOutcome, RepoSkipReason, RepoSource, ScanCounts, ScanRun, ScanStatus,
    SkippedScanRepo, Suggestion, SuggestionKey,
};

use super::*;
use crate::edits::CONFIDENCE_GUIDANCE;
use crate::lifecycle::Tally;
use crate::public_repo::{ClaimRepos, PublicRepoAnswer, ShowsOnAPage};
use crate::repo_scope::LimitRefusal;

/// Where the signed-in person stands with their GitHub link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubStep<'a> {
    /// No GitHub account linked yet.
    NotLinked,
    /// Linked and verified: a scan may start (after a fresh re-check).
    Verified { login: &'a str },
    /// Linked once, but the last check failed: verify again.
    NeedsReverify { login: &'a str },
}

/// The label of the button that starts a first scan.
pub const SCAN_LABEL: &str = "Scan my repos";

/// The label of the button that scans again after a finished scan.
pub const SCAN_AGAIN_LABEL: &str = "Scan again";

/// The label of the button that resumes a paused or interrupted scan.
pub const RESUME_SCAN_LABEL: &str = "Resume scan";

/// The label of the button that opens the exact-record preview.
pub const APPROVE_LABEL: &str = "Approve";

/// The label of the button that declines a suggestion.
pub const DECLINE_LABEL: &str = "Not me";

/// The queue's privacy statement (AC-003.3), always shown above the cards.
pub const PRIVATE_NOTICE: &str = "Private: only you can see these.";

/// What an empty scan says (AC-003.6).
pub const EMPTY_SCAN_NOTICE: &str = "We didn't find suggestions in your owned, public repos. \
     Forks and archived repos are skipped.";

/// What the queue says right after "Not me" (AC-006.2).
pub const DECLINED_NOTICE: &str = "Declined. Private: never published, won't be suggested again.";

/// The head of a scan's summary when the owner lists no GitHub account and
/// it read only her imports (AC-005.5, D-RRA-8).
pub const NO_ACCOUNT_TO_RECHECK: &str = "No GitHub account to re-check";

/// What an imported repo's card says (US-RRA-006, BR-RRA-1).
pub const NOT_YOURS_TO_PUBLISH: &str = "Not yours to publish.";

/// "Not yours to publish. Only an owner of github.com/rust-lang can publish
/// claims about this repo." for a suggestion about `rust-lang/cargo`.
pub fn not_yours_message(source_repo: &str) -> String {
    let owner = source_repo
        .split_once('/')
        .map_or(source_repo, |(owner, _)| owner);
    format!(
        "{NOT_YOURS_TO_PUBLISH} Only an owner of github.com/{owner} can publish claims about \
         this repo."
    )
}

/// The label of the button that restores a just-declined suggestion.
pub const UNDO_LABEL: &str = "Undo";

/// What a session opened with GitHub is told when she asks for something
/// only her ATProto account may do (ADR-003 §1).
pub const STEP_UP_HEADLINE: &str = "Sign in with your ATProto account first";

/// Which kinds of action ask for it, so she knows why this one did.
pub const STEP_UP_WHY: &str =
    "You are signed in with GitHub. Publishing a claim, retracting one, posting to Bluesky, \
     changing your GitHub accounts and forgetting your account all write to your own repo or \
     change who OpenLore knows you are, so they ask for the account that owns it.";

/// What a request answered this way did NOT do.
pub fn step_up_unchanged(handle: &str) -> String {
    format!(
        "Nothing changed: nothing was published, retracted or posted, your GitHub accounts and \
         your review queue are exactly as they were, and you are still signed in as @{handle}."
    )
}

/// The page that asks her to step up: why, what is unchanged, and the
/// ATProto door itself, so she can finish what she started from here.
pub fn step_up_page(handle: &str) -> String {
    page(
        "Sign in with your ATProto account",
        html! {
            h1 { (STEP_UP_HEADLINE) }
            p { (STEP_UP_WHY) }
            p { (step_up_unchanged(handle)) }
            (atproto_sign_in_form())
            p { a href="/review" { (BACK_TO_QUEUE) } }
        },
    )
}

/// What the queue says once every suggestion is settled: unlike an empty
/// scan, the scan did find suggestions and the owner reviewed them all.
pub fn all_reviewed_notice(tally: &Tally) -> String {
    format!(
        "You've reviewed every suggestion: {} declined, {} published.",
        tally.declined, tally.published
    )
}

/// Why a scan did not start (ADR-076 §2 budget).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanRefused {
    AlreadyScanning,
    DailyLimitReached,
    AppBusy,
}

/// The sentence explaining a refused scan.
pub fn scan_refused_message(refused: ScanRefused) -> &'static str {
    match refused {
        ScanRefused::AlreadyScanning => "Your scan is already running.",
        ScanRefused::DailyLimitReached => {
            "You have scanned 6 times today, the most a day allows. Please come back \
             tomorrow. Nothing was lost."
        }
        ScanRefused::AppBusy => {
            "OpenLore is busy scanning for other people right now. Please try again in a \
             few minutes. Nothing was lost."
        }
    }
}

/// What the queue reports about the owner's last action.
#[derive(Debug, Clone, Copy)]
pub enum QueueNotice<'a> {
    /// The scan the owner asked for did not start.
    ScanRefused(ScanRefused),
    /// The owner just declined this suggestion; it can still be undone.
    Declined(&'a SuggestionKey),
    /// The same, for a suggestion about a repo the page may not name
    /// (ADR-016 D3): an Undo form would carry the name, so there is none.
    DeclinedHidden,
    /// The scan did not start: no repo is chosen and none is named (AC-002.5).
    NothingToScan,
    /// The scan did not start: more repos are chosen than one scan reads.
    ScanOverLimit(LimitRefusal),
}

/// AC-002.5: a scan with nothing to read.
pub const NOTHING_TO_SCAN_MESSAGE: &str =
    "Choose at least one repo, or name a public repo, before scanning.";

/// "You can choose up to 10 repos per scan in total. You have 11 chosen. Untick 1 to scan."
pub fn scan_over_limit_message(refusal: LimitRefusal) -> String {
    format!(
        "You can choose up to {} repos per scan in total. You have {} chosen. Untick {} to scan.",
        refusal.limit, refusal.total, refusal.excess
    )
}

/// "5 repos read" (`1 repo read`).
pub fn repos_read_message(read: usize) -> String {
    match read {
        1 => "1 repo read".to_string(),
        n => format!("{n} repos read"),
    }
}

/// Everything the signed-in queue shows.
#[derive(Debug, Clone, Copy)]
pub struct QueueView<'a> {
    pub handle: &'a str,
    pub csrf_token: &'a str,
    pub github: GithubStep<'a>,
    pub latest_scan: Option<ScanRun>,
    /// The owner's pending suggestions (shown only while the link is verified).
    pub pending: &'a [Suggestion],
    /// How many of the owner's suggestions stand in each state (AC-004.7).
    pub tally: Tally,
    pub notice: Option<QueueNotice<'a>>,
}

/// `HH:MM` UTC of a Unix time.
pub fn utc_clock(unix_secs: i64) -> String {
    let of_day = unix_secs.rem_euclid(24 * 60 * 60);
    format!("{:02}:{:02}", of_day / 3600, (of_day % 3600) / 60)
}

/// The scan action the queue offers after `latest`.
fn scan_action(latest: Option<ScanRun>) -> Option<&'static str> {
    match latest.map(|run| run.status) {
        None => Some(SCAN_LABEL),
        Some(ScanStatus::Running) => None,
        Some(ScanStatus::RateLimited | ScanStatus::Interrupted) => Some(RESUME_SCAN_LABEL),
        Some(ScanStatus::Completed | ScanStatus::OwnershipFailed) => Some(SCAN_AGAIN_LABEL),
    }
}

/// The queue region: the target htmx swaps when a scan starts and while it
/// runs.
const QUEUE_REGION: &str = "#queue";

/// While a scan runs the queue region re-fetches itself this often.
const SCAN_POLL_TRIGGER: &str = "every 2s";

/// Whether the latest scan is still running, so the queue region should keep
/// re-fetching itself to show what it finds.
fn scan_running(latest: Option<ScanRun>) -> bool {
    latest.is_some_and(|run| run.status == ScanStatus::Running)
}

/// "Scanning your repos…", with what has landed so far once anything has.
fn scanning_notice(found: usize) -> String {
    match found {
        0 => "Scanning your repos…".to_string(),
        1 => "Scanning your repos… 1 suggestion so far".to_string(),
        n => format!("Scanning your repos… {n} suggestions so far"),
    }
}

/// What the latest scan says above the cards, if anything.
fn scan_notice(latest: Option<ScanRun>, pending: &[Suggestion], tally: &Tally) -> Option<String> {
    let run = latest?;
    match run.status {
        ScanStatus::Running => Some(scanning_notice(pending.len())),
        ScanStatus::Completed if pending.is_empty() && tally.all_reviewed() => {
            Some(all_reviewed_notice(tally))
        }
        ScanStatus::Completed if pending.is_empty() => Some(EMPTY_SCAN_NOTICE.to_string()),
        ScanStatus::RateLimited => Some(format!(
            "GitHub is busy, resuming at {} UTC. The suggestions found so far are kept, \
             and the scan picks up again on its own then.",
            run.resume_after
                .map_or_else(|| "a later time".to_string(), utc_clock)
        )),
        ScanStatus::Interrupted => Some(
            "Your last scan was interrupted. The suggestions found so far are kept; press \
             Resume scan to finish it."
                .to_string(),
        ),
        ScanStatus::Completed | ScanStatus::OwnershipFailed => None,
    }
}

/// What a completed scan found (AC-010.5, DWD-11): ownership was re-checked
/// first, how many suggestions are new, and — when any — how many of the
/// keys it derived were already published or declined (declined stay
/// hidden). Every count is of that scan's derived keys only.
pub fn scan_summary(counts: ScanCounts) -> String {
    summary_after("Ownership re-checked ✓".to_string(), counts)
}

/// One listed account's bio check in the latest scan, by the login it is
/// listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountChecked<'a> {
    pub login: &'a str,
    pub outcome: AccountCheckOutcome,
}

/// "Ownership re-checked: priyaraman ✓ · priya-tidal ✗": each account's
/// check in the latest scan, in account order.
pub fn accounts_rechecked(checks: &[AccountChecked<'_>]) -> String {
    let each: Vec<String> = checks
        .iter()
        .map(|check| match check.outcome {
            AccountCheckOutcome::Passed => format!("{} ✓", check.login),
            AccountCheckOutcome::Failed => format!("{} ✗", check.login),
            AccountCheckOutcome::NotReached => format!("{} not reached", check.login),
        })
        .collect();
    format!("Ownership re-checked: {}", each.join(" · "))
}

/// What a completed scan found, its head naming each account's check when
/// the scan recorded them.
pub fn scan_summary_by_account(counts: ScanCounts, checks: &[AccountChecked<'_>]) -> String {
    if checks.is_empty() {
        scan_summary(counts)
    } else {
        summary_after(accounts_rechecked(checks), counts)
    }
}

/// Why an account's repos were not read in the latest scan, and what to do
/// (journey mockup 4); nothing for an account whose check passed. It names
/// the account, never its bio, its links or the DID.
///
/// A failed check means NEITHER public source proved the DID (ADR-ADR-002),
/// so both are named and the social-accounts link comes first: that is the
/// proof going forward, and the bio is the fallback on its way out. It never
/// asks the owner to tidy a link they pasted (a share query or a fragment is
/// stripped before admission) and never says a Bluesky handle does not
/// exist (what a check sees is a document that does not confirm it).
pub fn account_check_message(check: &AccountChecked<'_>) -> Option<String> {
    match check.outcome {
        AccountCheckOutcome::Passed => None,
        AccountCheckOutcome::Failed => Some(format!(
            "github.com/{} no longer proves your DID — neither its bio nor a Bluesky link in \
             its social accounts — so its repos were not read and its suggestions are hidden. \
             Add your Bluesky profile link to its GitHub social accounts, or put the DID back \
             in its bio while that fallback stands, then verify.",
            check.login
        )),
        AccountCheckOutcome::NotReached => Some(format!(
            "{}: GitHub could not be reached, so its repos were not read. Nothing was lost. \
             Scan again later.",
            check.login
        )),
    }
}

/// `head` then the counts of what a scan found.
fn summary_after(head: String, counts: ScanCounts) -> String {
    let new = match counts.new {
        1 => "1 new suggestion".to_string(),
        n => format!("{n} new suggestions"),
    };
    let published = (counts.already_published > 0)
        .then(|| format!("{} already published", counts.already_published));
    let declined = (counts.declined_hidden > 0)
        .then(|| format!("{} declined (hidden)", counts.declined_hidden));
    // ADR-015 D4: what a complete scan took out of the queue, named only
    // when it took something. A scan that withdrew nothing says nothing.
    let withdrawn = (counts.withdrawn > 0).then(|| format!("{} withdrawn", counts.withdrawn));
    [head, new]
        .into_iter()
        .chain(published)
        .chain(declined)
        .chain(withdrawn)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Why a chosen repo was skipped and the fix (AC-002.4): it names the repo,
/// never its owner's bio, links or DID. An unverified account is one whose
/// TWO public sources both stopped proving the DID (ADR-ADR-002), so both
/// are named and the social-accounts link comes first; the fix never asks
/// for a pasted link to be tidied and never says a handle does not exist.
pub fn skipped_repo_message(skipped: &SkipRow) -> String {
    let wording = skip_wording(skipped.reason, skipped.source);
    match skipped.full_name.as_deref() {
        Some(full_name) => format!(
            "Skipped {full_name}: {} since you chose it. {}",
            wording.named_reason, wording.fix
        ),
        // The SAME reason, said without the name (ADR-016 I-PUB-1): the
        // gate withholds which repo it was, never why it was passed over.
        None => format!(
            "Skipped {}: {} {}",
            whose(skipped.source),
            wording.nameless_reason,
            wording.fix
        ),
    }
}

/// What ONE skipped repo's line says, whether or not the gate confirmed
/// its name: why this repo was not read, in the two forms the line takes,
/// and the one way out of her choice it has. Both forms come from the same
/// reason, so neither can say something true only of another reason.
struct SkipWording {
    /// Why, after the repo's name: "archived".
    named_reason: &'static str,
    /// Why, standing on its own: "it is archived."
    nameless_reason: &'static str,
    /// What she does about it.
    fix: String,
}

/// The only fix an unverified account's skip has: it names no repo, so a
/// nameless line says it unchanged.
const ACCOUNT_UNVERIFIED_FIX: &str =
    "Add your Bluesky profile link to its GitHub social accounts, or put the DID back in its \
     bio, then verify.";

/// Why `reason` left the repo unread and what she does about it. ONE total
/// match: a reason gets its own sentence in both forms of the line, and the
/// way out comes from [`way_out`] alone.
fn skip_wording(reason: RepoSkipReason, source: RepoSource) -> SkipWording {
    let (named_reason, nameless_reason, fix) = match reason {
        RepoSkipReason::Archived => (
            "archived",
            "it is archived.",
            format!("{}, or unarchive it on GitHub.", way_out(source)),
        ),
        RepoSkipReason::Fork => ("a fork", "it is a fork.", format!("{}.", way_out(source))),
        RepoSkipReason::MissingOrTransferred => (
            "missing or owned by someone else",
            "it is no longer public, was removed, or has a new owner.",
            format!("{}.", way_out(source)),
        ),
        RepoSkipReason::AccountUnverified => (
            "its account proves your DID in neither its bio nor its social accounts",
            "its account proves your DID in neither its bio nor its social accounts.",
            ACCOUNT_UNVERIFIED_FIX.to_string(),
        ),
    };
    SkipWording {
        named_reason,
        nameless_reason,
        fix,
    }
}

/// How she takes a skipped repo out of her choice: one of an account's
/// repos is unticked, an import is removed on Choose repos (it has no
/// tick). The ONE place that decides it, for every line of the page.
fn way_out(source: RepoSource) -> &'static str {
    match source {
        RepoSource::Account(_) => "Untick it",
        RepoSource::Imported(_) => "Remove it on Choose repos",
    }
}

/// How a nameless line calls the repo: the one thing it may say about it
/// is how she came to choose it.
fn whose(source: RepoSource) -> &'static str {
    match source {
        RepoSource::Account(_) => "a repo you chose",
        RepoSource::Imported(_) => "a repo you imported",
    }
}

/// One repo a scan passed over, as the queue shows it (ADR-016 D3,
/// I-PUB-1): named only when the gate just confirmed the repo is public.
/// The line itself is shown either way — a scan that read one repo fewer
/// says so even about a repo it may not name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipRow {
    pub source: RepoSource,
    pub reason: RepoSkipReason,
    /// `owner/name`, or `None` when the gate did not confirm it.
    pub full_name: Option<String>,
}

impl SkipRow {
    /// The skip as the queue shows it: named when `shown`, nameless when
    /// the gate did not confirm it.
    pub fn of(skipped: &SkippedScanRepo, shown: bool) -> Self {
        Self {
            source: skipped.source,
            reason: skipped.reason,
            full_name: shown.then(|| skipped.full_name.clone()),
        }
    }
}

/// "No GitHub account to re-check · 1 repo read · 3 new suggestions": a
/// scan of an owner without accounts read only her imports. A run with no
/// plan to count says nothing about repos read: "No GitHub account to
/// re-check · 3 new suggestions".
pub fn imports_only_summary(repos_read: Option<usize>, counts: ScanCounts) -> String {
    let head = match repos_read.map(repos_read_message) {
        Some(read) => format!("{NO_ACCOUNT_TO_RECHECK} · {read}"),
        None => NO_ACCOUNT_TO_RECHECK.to_string(),
    };
    summary_after(head, counts)
}

/// Whose queue is shown: an owner with a verified account, or one with no
/// account who named public repos (D-RRA-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueueHead<'a> {
    Account { login: &'a str },
    NoAccount,
}

/// The summary of the latest scan, once it has completed.
fn completed_summary(
    head: QueueHead<'_>,
    latest: Option<ScanRun>,
    checks: &[AccountChecked<'_>],
) -> Option<String> {
    latest
        .filter(|run| run.status == ScanStatus::Completed)
        .map(|run| match head {
            QueueHead::Account { .. } => scan_summary_by_account(run.counts, checks),
            QueueHead::NoAccount => imports_only_summary(run.repos_read, run.counts),
        })
}

/// Why each account the latest finished scan did not read was not read.
fn account_check_notices(latest: Option<ScanRun>, checks: &[AccountChecked<'_>]) -> Markup {
    let finished = latest.is_some_and(|run| run.status != ScanStatus::Running);
    html! {
        @if finished {
            @for message in checks.iter().filter_map(account_check_message) {
                p role="status" { (message) }
            }
        }
    }
}

/// ADR-016 D3: what the queue says instead of the rows it left out. It
/// names no repo and gives no count per repo, so her own queue tells
/// nobody — her included — the name of a repo GitHub does not call public.
pub const QUEUE_HIDDEN_NOTICE: &str =
    "Some suggestions are hidden because their repos are not public or could not be checked";

/// Every repo a queue card of `suggestion` names (ADR-016 D2): the
/// subject, the philosophy, every evidence link, every reason, and the
/// repo path the scan derived it from.
pub fn suggestion_repos(suggestion: &Suggestion) -> ClaimRepos {
    let mut texts: Vec<&str> = vec![suggestion.key.object.as_str()];
    texts.extend(suggestion.evidence.iter().map(String::as_str));
    texts.extend(suggestion.why.iter().map(String::as_str));
    ClaimRepos::of(&suggestion.key.subject, &texts).and_path(&suggestion.source_repo)
}

/// The repo a skipped-repo line names (ADR-016 D3: a skipped repo is named
/// on the queue, so it passes the same gate).
pub fn skipped_repos(skipped: &SkippedScanRepo) -> ClaimRepos {
    ClaimRepos::default().and_path(&skipped.full_name)
}

/// Which of the owner's pending suggestions her queue renders, and whether
/// it left any out (ADR-016 D3). PURE.
pub fn shown_suggestions(
    pending: &[Suggestion],
    answer: &PublicRepoAnswer,
) -> (Vec<Suggestion>, bool) {
    let shown: Vec<Suggestion> = pending
        .iter()
        .filter(|suggestion| suggestion_repos(suggestion).shows(answer))
        .cloned()
        .collect();
    let hidden = shown.len() < pending.len();
    (shown, hidden)
}

/// How her queue renders each repo its scan passed over: every one of them
/// is said, and one whose name the gate did not confirm is said without it
/// (ADR-016 D3, I-PUB-1). Nothing is left out, so no skip adds to the
/// hidden notice. PURE.
pub fn shown_skips(skipped: &[SkippedScanRepo], answer: &PublicRepoAnswer) -> Vec<SkipRow> {
    skipped
        .iter()
        .map(|skip| SkipRow::of(skip, skipped_repos(skip).shows(answer)))
        .collect()
}

/// What the latest scan adds to the queue beyond its counts: the chosen
/// repos it skipped, each account's check, and the account each pending
/// suggestion came from (by the login it is listed under).
#[derive(Debug, Clone, Copy, Default)]
pub struct ScanDetails<'a> {
    pub skipped: &'a [SkipRow],
    pub account_checks: &'a [AccountChecked<'a>],
    pub card_accounts: &'a [(SuggestionKey, &'a str)],
    /// The pending suggestions about repos she imported: never hers to publish.
    pub card_imported: &'a [SuggestionKey],
    /// Whether she lists any imported repo (then a scan needs no account).
    pub imports_listed: bool,
    /// Whether the gate left a suggestion out (ADR-016 D3): the page says
    /// so once, with no name and no count. A repo the scan passed over is
    /// never left out — it is said nameless instead — so it adds nothing
    /// here.
    pub hidden: bool,
}

impl<'a> ScanDetails<'a> {
    /// Where the pending suggestion `key` came from, as its card says.
    fn card_source(&self, key: &SuggestionKey) -> CardSource<'a> {
        if self.card_imported.contains(key) {
            CardSource::Imported
        } else {
            CardSource::Account(self.account_of(key))
        }
    }

    /// The account the pending suggestion `key` came from.
    fn account_of(&self, key: &SuggestionKey) -> Option<&'a str> {
        self.card_accounts
            .iter()
            .find(|(card, _)| card == key)
            .map(|(_, login)| *login)
    }
}

/// The hidden fields naming a suggestion in its card's forms.
fn key_fields(key: &SuggestionKey) -> Markup {
    html! {
        input type="hidden" name="subject" value=(key.subject);
        input type="hidden" name="predicate" value=(key.predicate);
        input type="hidden" name="object" value=(key.object);
    }
}

/// The form that previews every ticked card at once.
const APPROVE_SELECTED_FORM: &str = "approve-selected";

/// The button that previews every ticked card at once.
pub const APPROVE_SELECTED_LABEL: &str = "Approve selected";

/// The card's tick box, submitted by the "Approve selected" form.
fn selection_box(key: &SuggestionKey) -> Markup {
    let label = format!(
        "Select {} embodies {}",
        repo_path(&key.subject),
        philosophy_slug(&key.object)
    );
    html! {
        label class="select" {
            input type="checkbox" name=(SELECTION_FIELD) value=(selection_value(key))
                form=(APPROVE_SELECTED_FORM) aria-label=(label);
            " Select"
        }
    }
}

/// "Approve selected": the ticked cards' boxes belong to this form.
fn approve_selected_form(csrf_token: &str) -> Markup {
    html! {
        form id=(APPROVE_SELECTED_FORM) method="post" action="/review/approve-selected" {
            (csrf_field(csrf_token))
            button type="submit" { (APPROVE_SELECTED_LABEL) }
        }
    }
}

/// How a card action is sent: Approve opens its preview inside the card
/// with htmx (a plain post without JavaScript); the others load a page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CardSwap {
    InCard,
    Page,
}

/// One action of a card: a form naming the suggestion, its button bound to
/// the triage key `triage_key`.
fn card_action(
    action: &str,
    triage_key: &str,
    label: &str,
    key: &SuggestionKey,
    csrf_token: &str,
    swap: CardSwap,
) -> Markup {
    let in_card = swap == CardSwap::InCard;
    html! {
        form method="post" action=(action) hx-post=[in_card.then_some(action)]
            hx-target=[in_card.then_some("closest article")]
            hx-select=[in_card.then_some(OUTCOME_REGION)]
            hx-swap=[in_card.then_some("innerHTML")] {
            (csrf_field(csrf_token))
            (key_fields(key))
            button type="submit" data-key=(triage_key) { (label) }
        }
    }
}

/// Where a card's suggestion came from: one of her accounts (by the login
/// it is listed under, when known), or a repo she imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardSource<'a> {
    Account(Option<&'a str>),
    Imported,
}

/// One evidence-backed card (AC-003.2): confidence, why, evidence, actions.
/// Its stable id and `hx-morph-skip-children` let the 2 s refresh during a
/// scan add and remove cards without touching one's contents, so a preview
/// opened inside a card stays open.
fn suggestion_card(suggestion: &Suggestion, source: CardSource<'_>, csrf_token: &str) -> Markup {
    match source {
        CardSource::Account(login) => owned_card(suggestion, login, csrf_token),
        CardSource::Imported => imported_card(suggestion, csrf_token),
    }
}

/// A card about a repo one of her accounts owns: Select, Approve, Edit and
/// "Not me".
fn owned_card(suggestion: &Suggestion, login: Option<&str>, csrf_token: &str) -> Markup {
    html! {
        article id=(card_id(&suggestion.key)) hx-morph-skip-children {
            (selection_box(&suggestion.key))
            h2 { (suggestion_headline(&suggestion.key)) }
            @if let Some(login) = login {
                p { "from github.com/" (login) }
            }
            (card_reasons(suggestion, true))
            (card_action("/review/approve", "a", APPROVE_LABEL, &suggestion.key, csrf_token, CardSwap::InCard))
            (card_action("/review/edit", "e", EDIT_LABEL, &suggestion.key, csrf_token, CardSwap::Page))
            (card_action("/review/decline", "n", DECLINE_LABEL, &suggestion.key, csrf_token, CardSwap::Page))
        }
    }
}

/// A card about a repo she imported (BR-RRA-1): "Not yours to publish",
/// who can, and Decline as its only control: nothing on it leads to a
/// publish, nor away from the queue.
fn imported_card(suggestion: &Suggestion, csrf_token: &str) -> Markup {
    html! {
        article id=(card_id(&suggestion.key)) hx-morph-skip-children {
            h2 {
                (repo_path(&suggestion.key.subject)) " embodies "
                (philosophy_slug(&suggestion.key.object))
            }
            p { strong { (not_yours_message(&suggestion.source_repo)) } }
            (card_reasons(suggestion, false))
            (card_action("/review/decline", "n", IMPORTED_DECLINE_LABEL, &suggestion.key, csrf_token, CardSwap::Page))
        }
    }
}

/// A card's confidence, why and evidence (linked when `linked`).
fn card_reasons(suggestion: &Suggestion, linked: bool) -> Markup {
    html! {
        p {
            "Confidence " (confidence_with_bucket(suggestion.confidence_bp))
        }
        p { "Why: " (suggestion.why.join("; ")) }
        p {
            "Evidence: "
            @for url in &suggestion.evidence {
                @if linked {
                    a href=(url) { (url) } " "
                } @else {
                    (url) " "
                }
            }
        }
    }
}

/// The label of an imported card's decline button (D-RRA-10: the same
/// action as "Not me").
pub const IMPORTED_DECLINE_LABEL: &str = "Decline";

/// The card's edit button label (US-BRA-005).
pub const EDIT_LABEL: &str = "Edit";

/// The edit form's button that previews the edited claim.
pub const PREVIEW_LABEL: &str = "Preview";

/// The edit form of one suggestion: what the owner typed so far and, when
/// her confidence was refused, the guidance (approval stays blocked).
pub struct EditView<'a> {
    pub suggestion: &'a Suggestion,
    pub csrf_token: &'a str,
    /// The philosophies offered (the whole vocabulary).
    pub choices: &'a [String],
    /// The philosophy currently chosen.
    pub chosen: &'a str,
    /// The confidence as typed.
    pub typed_confidence: &'a str,
    /// Why the typed confidence was refused, if it was.
    pub guidance: Option<&'a str>,
}

/// Edit a suggestion before approving it (AC-005.1–005.5): swap the
/// philosophy, set the confidence, preview. Nothing is written here; Cancel
/// returns to the queue with the suggestion unchanged.
pub fn edit_page(view: &EditView<'_>) -> String {
    let key = &view.suggestion.key;
    page(
        "Edit before approving",
        html! {
            h1 { "Edit before approving" }
            p { (suggestion_headline(key)) }
            p {
                "Suggested confidence " (confidence_text(view.suggestion.confidence_bp))
                ". Your edit stays private until you publish it."
            }
            form method="post" action="/review/edit/preview" {
                (csrf_field(view.csrf_token))
                input type="hidden" name="subject" value=(key.subject);
                input type="hidden" name="predicate" value=(key.predicate);
                input type="hidden" name="suggested_object" value=(key.object);
                label {
                    "Philosophy "
                    select name="object" {
                        @for object in view.choices {
                            option value=(object) selected[object == view.chosen] {
                                (philosophy_slug(object))
                            }
                        }
                    }
                }
                label {
                    "Confidence (0.00 to 1.00) "
                    input type="text" name="confidence" inputmode="decimal"
                        value=(view.typed_confidence) title=(CONFIDENCE_GUIDANCE);
                }
                @if let Some(guidance) = view.guidance {
                    p role="alert" { (guidance) }
                }
                button type="submit" { (PREVIEW_LABEL) }
            }
            p { a href="/review" { (CANCEL_LABEL) } }
        },
    )
}

/// The just-declined notice and its Undo (AC-006.2 / AC-006.5).
fn declined_notice(key: &SuggestionKey, csrf_token: &str) -> Markup {
    html! {
        p role="status" { (DECLINED_NOTICE) }
        form method="post" action="/review/undo" {
            (csrf_field(csrf_token))
            (key_fields(key))
            button type="submit" { (UNDO_LABEL) }
        }
    }
}

/// The verified owner's queue: privacy statement, scan state (naming the
/// chosen repos its latest scan skipped), cards.
fn verified_queue(head: QueueHead<'_>, view: &QueueView<'_>, details: &ScanDetails<'_>) -> Markup {
    html! {
        @if let QueueHead::Account { login } = head {
            p {
                "GitHub: github.com/" (login) " (verified) · "
                a href="/github" { "Manage your GitHub link" }
            }
        }
        h1 { "Your suggestions" }
        p { strong { (PRIVATE_NOTICE) } }
        @let polling = scan_running(view.latest_scan);
        div id="queue" hx-get=[polling.then_some("/review")]
            hx-trigger=[polling.then_some(SCAN_POLL_TRIGGER)]
            hx-select=[polling.then_some(QUEUE_REGION)]
            hx-swap=[polling.then_some("outerMorph")] {
            @match view.notice {
                Some(QueueNotice::ScanRefused(refused)) => {
                    p role="alert" { (scan_refused_message(refused)) }
                }
                Some(QueueNotice::DeclinedHidden) => { p role="status" { (DECLINED_NOTICE) } }
                Some(QueueNotice::Declined(key)) => {
                    (declined_notice(key, view.csrf_token))
                }
                Some(QueueNotice::NothingToScan) => {
                    p role="alert" { (NOTHING_TO_SCAN_MESSAGE) " " (choose_repos_link()) }
                }
                Some(QueueNotice::ScanOverLimit(refusal)) => {
                    p role="alert" { (scan_over_limit_message(refusal)) }
                }
                None => {}
            }
            @if let Some(summary) = completed_summary(head, view.latest_scan, details.account_checks) {
                p role="status" { (summary) }
            }
            (account_check_notices(view.latest_scan, details.account_checks))
            @if let Some(run) = view.latest_scan.filter(|run| run.status == ScanStatus::Completed) {
                @if let Some(read) = run.repos_read {
                    p role="status" { (repos_read_message(read)) }
                }
                @for skip in details.skipped {
                    p role="status" { (skipped_repo_message(skip)) }
                }
            }
            @if details.hidden {
                p role="status" { (QUEUE_HIDDEN_NOTICE) }
            }
            @if let Some(notice) = scan_notice(view.latest_scan, view.pending, &view.tally) {
                p role="status" { (notice) }
            }
            @if view.tally.published > 0 {
                p { (view.pending.len()) " pending · " (view.tally.published) " published" }
            }
            @if let Some(label) = scan_action(view.latest_scan) {
                form method="post" action="/scan" hx-post="/scan" hx-target=(QUEUE_REGION)
                    hx-select=(QUEUE_REGION) hx-swap="outerMorph" {
                    (csrf_field(view.csrf_token))
                    button type="submit" { (label) }
                }
            }
            @if !view.pending.is_empty() {
                (approve_selected_form(view.csrf_token))
            }
            @for suggestion in view.pending {
                (suggestion_card(suggestion, details.card_source(&suggestion.key), view.csrf_token))
            }
        }
        p data-triage-keys="a e n j k" {
            "Keyboard: A approve · E edit · N not me · J/K next/previous suggestion"
        }
        script src="/assets/triage.js" {}
    }
}

/// The link to "Choose repos" (US-RRA-001).
fn choose_repos_link() -> Markup {
    html! { a href=(REPOS_PATH) { (CHOOSE_REPOS_LABEL) } }
}

/// The signed-in review queue: the GitHub step until ownership is proven,
/// then the private queue.
pub fn review_page(view: &QueueView<'_>) -> String {
    review_page_naming_skips(view, &[])
}

/// The review queue, its completed latest scan's summary naming each chosen
/// repo that scan `skipped`, with why and the fix.
pub fn review_page_naming_skips(view: &QueueView<'_>, skipped: &[SkipRow]) -> String {
    review_page_of_scan(
        view,
        &ScanDetails {
            skipped,
            ..ScanDetails::default()
        },
    )
}

/// The review queue with what its latest scan adds ([`ScanDetails`]).
pub fn review_page_of_scan(view: &QueueView<'_>, details: &ScanDetails<'_>) -> String {
    page_with_nav(
        "Your review queue",
        NavChrome::SignedIn {
            handle: view.handle,
            csrf_token: view.csrf_token,
            current: Some(NavSection::Queue),
        },
        html! {
            p { "Signed in as @" (view.handle) }
            (add_repo_form(view.csrf_token))
            @match view.github {
                GithubStep::NotLinked if details.imports_listed => {
                    p {
                        "No GitHub account linked: your scans read only the repos you named. "
                        a href="/github" { "Verify GitHub ownership" }
                    }
                    (verified_queue(QueueHead::NoAccount, view, details))
                }
                GithubStep::NotLinked => {
                    p { "Before anything is scanned, verify that your GitHub account is yours." }
                    a href="/github" { "Verify GitHub ownership" }
                }
                GithubStep::NeedsReverify { login } => {
                    // NEITHER public source proves it (ADR-ADR-002): both are
                    // named, the social-accounts link first. The "changed
                    // hands" clause is kept verbatim: it names a DIFFERENT
                    // case (another person holds that account now), not a
                    // second source.
                    p role="alert" {
                        "github.com/" (login) " no longer proves your DID, in neither its bio \
                         nor a Bluesky link among its social accounts, so we didn't scan. \
                         Your published claims are untouched; your pending suggestions are \
                         hidden until you re-verify: add your Bluesky profile link to that \
                         profile's GitHub social accounts, or put your DID back in its bio \
                         while that fallback stands (or, if that account changed hands, link \
                         your own), then verify."
                    }
                    (account_check_notices(view.latest_scan, details.account_checks))
                    a href="/github" { "Verify GitHub ownership" }
                }
                GithubStep::Verified { login } => {
                    (verified_queue(QueueHead::Account { login }, view, details))
                }
            }
        },
    )
}

/// The scan-status fragment the queue polls (`data-scan-status`).
pub fn scan_status_page(status: &str) -> String {
    page(
        "Scan status",
        html! {
            div data-scan-status=(status) { "Scan status: " (status) }
            (back_to_queue())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn completed_queue(tally: Tally) -> String {
        review_page(&QueueView {
            handle: "priyaraman.bsky.social",
            csrf_token: "csrf",
            github: GithubStep::Verified {
                login: "priyaraman",
            },
            latest_scan: Some(ScanRun {
                status: ScanStatus::Completed,
                resume_after: None,
                counts: ScanCounts::default(),
                repos_read: Some(0),
            }),
            pending: &[],
            tally,
            notice: None,
        })
    }

    /// Every line her queue can say about a repo a scan passed over: one
    /// row per reason, for a repo of one of her accounts and for an import,
    /// named and nameless. The nameless form says THAT reason without the
    /// name — never another reason's sentence (ADR-016 I-PUB-1) — and one
    /// way out per source, from [`way_out`] alone.
    #[test]
    fn a_passed_over_repo_says_its_own_reason_named_or_not() {
        let named = "priyaraman/tidepool";
        let table = [
            (
                RepoSkipReason::Archived,
                RepoSource::Account(1),
                "Skipped priyaraman/tidepool: archived since you chose it. Untick it, or \
                 unarchive it on GitHub.",
                "Skipped a repo you chose: it is archived. Untick it, or unarchive it on GitHub.",
            ),
            (
                RepoSkipReason::Archived,
                RepoSource::Imported(7),
                "Skipped priyaraman/tidepool: archived since you chose it. Remove it on Choose \
                 repos, or unarchive it on GitHub.",
                "Skipped a repo you imported: it is archived. Remove it on Choose repos, or \
                 unarchive it on GitHub.",
            ),
            (
                RepoSkipReason::Fork,
                RepoSource::Account(1),
                "Skipped priyaraman/tidepool: a fork since you chose it. Untick it.",
                "Skipped a repo you chose: it is a fork. Untick it.",
            ),
            (
                RepoSkipReason::Fork,
                RepoSource::Imported(7),
                "Skipped priyaraman/tidepool: a fork since you chose it. Remove it on Choose \
                 repos.",
                "Skipped a repo you imported: it is a fork. Remove it on Choose repos.",
            ),
            (
                RepoSkipReason::MissingOrTransferred,
                RepoSource::Account(1),
                "Skipped priyaraman/tidepool: missing or owned by someone else since you chose \
                 it. Untick it.",
                "Skipped a repo you chose: it is no longer public, was removed, or has a new \
                 owner. Untick it.",
            ),
            (
                RepoSkipReason::MissingOrTransferred,
                RepoSource::Imported(7),
                "Skipped priyaraman/tidepool: missing or owned by someone else since you chose \
                 it. Remove it on Choose repos.",
                "Skipped a repo you imported: it is no longer public, was removed, or has a new \
                 owner. Remove it on Choose repos.",
            ),
            (
                RepoSkipReason::AccountUnverified,
                RepoSource::Account(1),
                "Skipped priyaraman/tidepool: its account proves your DID in neither its bio nor \
                 its social accounts since you chose it. Add your Bluesky profile link to its \
                 GitHub social accounts, or put the DID back in its bio, then verify.",
                "Skipped a repo you chose: its account proves your DID in neither its bio nor its \
                 social accounts. Add your Bluesky profile link to its GitHub social accounts, or \
                 put the DID back in its bio, then verify.",
            ),
            (
                RepoSkipReason::AccountUnverified,
                RepoSource::Imported(7),
                "Skipped priyaraman/tidepool: its account proves your DID in neither its bio nor \
                 its social accounts since you chose it. Add your Bluesky profile link to its \
                 GitHub social accounts, or put the DID back in its bio, then verify.",
                "Skipped a repo you imported: its account proves your DID in neither its bio nor \
                 its social accounts. Add your Bluesky profile link to its GitHub social \
                 accounts, or put the DID back in its bio, then verify.",
            ),
        ];
        for (reason, source, with_name, without_name) in table {
            let shown = SkipRow {
                source,
                reason,
                full_name: Some(named.to_string()),
            };
            let withheld = SkipRow {
                full_name: None,
                ..shown.clone()
            };
            assert_eq!(
                skipped_repo_message(&shown),
                with_name,
                "the named line of {reason:?} from {source:?}"
            );
            let nameless = skipped_repo_message(&withheld);
            assert_eq!(
                nameless, without_name,
                "the nameless line of {reason:?} from {source:?}"
            );
            assert!(
                !nameless.contains("tidepool") && !nameless.contains("priyaraman"),
                "a nameless line names no part of the repo: {nameless:?}"
            );
            // The two ways out are never offered for the same repo: told
            // the wrong one she looks for a control that is not there.
            let wrong = match source {
                RepoSource::Account(_) => "Remove it",
                RepoSource::Imported(_) => "Untick it",
            };
            for line in [skipped_repo_message(&shown), nameless] {
                assert!(
                    !line.contains(wrong),
                    "{line:?} offers {wrong:?}, the way out of another kind of repo"
                );
            }
        }
    }

    proptest! {
        /// Universe: settled tallies with nothing pending, after a completed
        /// scan. A queue the owner has fully reviewed says so with its
        /// declined and published counts; only a queue with nothing ever
        /// suggested says the scan found nothing.
        #[test]
        fn a_fully_reviewed_queue_is_not_mistaken_for_an_empty_scan(
            declined in 0usize..5, published in 0usize..5, retracted in 0usize..3,
        ) {
            let tally = Tally { pending: 0, declined, published, retracted };
            let page = completed_queue(tally);
            let settled = declined + published + retracted > 0;
            prop_assert_eq!(page.contains(EMPTY_SCAN_NOTICE), !settled);
            prop_assert_eq!(page.contains(&all_reviewed_notice(&tally)), settled);
            if settled {
                let counts = format!("{declined} declined, {published} published");
                prop_assert!(page.contains(&counts), "{}", page);
            }
        }

        /// Universe: a completed scan's counts. The summary always says
        /// ownership was re-checked and how many are new (so "0 new" when
        /// nothing is), and names each settled count exactly when nonzero.
        #[test]
        fn a_scan_summary_names_exactly_that_scans_counts(
            new in 0usize..20, already_published in 0usize..20, declined_hidden in 0usize..20,
        ) {
            let summary = scan_summary(ScanCounts {
                new,
                already_published,
                declined_hidden,
                withdrawn: 0,
            });
            prop_assert!(summary.starts_with("Ownership re-checked ✓ · "), "{}", summary);
            let new_part = format!(" · {new} new suggestion");
            prop_assert!(summary.contains(&new_part), "{}", summary);
            let published = format!(" · {already_published} already published");
            prop_assert_eq!(summary.contains(&published), already_published > 0);
            let declined = format!(" · {declined_hidden} declined (hidden)");
            prop_assert_eq!(summary.contains(&declined), declined_hidden > 0);
        }
    }

    /// Mutation pin (Phase 5): the over-limit refusal names the cap, the
    /// total and how many to untick.
    #[test]
    fn an_over_limit_scan_says_how_many_to_untick() {
        let refusal = LimitRefusal {
            limit: 10,
            total: 12,
            excess: 2,
        };
        assert_eq!(
            scan_over_limit_message(refusal),
            "You can choose up to 10 repos per scan in total. You have 12 chosen. Untick 2 to scan."
        );
    }

    /// Mutation pin (Phase 5): each card names the account its own
    /// suggestion came from, not another card's.
    #[test]
    fn each_card_names_the_account_its_suggestion_came_from() {
        let suggestion = |subject: &str| Suggestion {
            key: SuggestionKey {
                subject: subject.into(),
                predicate: "embodiesPhilosophy".into(),
                object: "org.openlore.philosophy.memory-safety".into(),
            },
            confidence_bp: 2500,
            evidence: vec![],
            why: vec![],
            source_repo: subject.trim_start_matches("github:").into(),
        };
        let pending = [
            suggestion("github:priyaraman/tidepool"),
            suggestion("github:priya-tidal/kelp"),
        ];
        let card_accounts = [
            (pending[0].key.clone(), "priyaraman"),
            (pending[1].key.clone(), "priya-tidal"),
        ];
        let page = review_page_of_scan(
            &QueueView {
                handle: "priyaraman.bsky.social",
                csrf_token: "csrf",
                github: GithubStep::Verified {
                    login: "priyaraman",
                },
                latest_scan: None,
                pending: &pending,
                tally: Tally {
                    pending: 2,
                    declined: 0,
                    published: 0,
                    retracted: 0,
                },
                notice: None,
            },
            &ScanDetails {
                card_accounts: &card_accounts,
                ..ScanDetails::default()
            },
        );
        let cards: Vec<&str> = page.split("<article").skip(1).collect();
        assert_eq!(cards.len(), 2, "{page}");
        assert!(
            cards[0].contains("from github.com/priyaraman<"),
            "{}",
            cards[0]
        );
        assert!(
            cards[1].contains("from github.com/priya-tidal<"),
            "{}",
            cards[1]
        );
    }
}
