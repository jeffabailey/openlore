# Accessibility and Usability Review

**Target:** Whole repository (`/Users/jeffbailey/Projects/foss/leading/openlore` — `crates/review-domain/src/views/`, `crates/viewer-domain/src/`, `atproto/src/card.ts`)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Semantic HTML | 5/10 | Missing `lang` on `<html>` across `viewer-domain` (`common.rs:262`), duplicate `id="linked-identities-heading"` on `/search`, missing/duplicate `<h1>` in `review-domain`, and tables without `scope`/`caption` |
| Keyboard Navigation | 6/10 | Single-key triage shortcuts (`a/e/n/j/k`) lack modifier-key guards (hijacking `Ctrl+A`/`Cmd+A`) and disable/remap controls (`mod.rs:190-201`); no skip link before 9-link viewer nav |
| Screen Reader Support | 5/10 | Form validation alerts are not linked to inputs via `aria-describedby`/`aria-invalid` (`queue.rs:588-595`, `landing.rs:72-91`, `share.rs:51-75`); multiple `<nav>` landmarks lack `aria-label` |
| Color/Contrast | 7/10 | All text pairs pass 4.5:1 in light and dark themes, but input borders (`--border`: 1.28–1.47:1) and input focus outlines (`--accent-soft`: 1.09–1.31:1) fail 3:1 non-text contrast |
| Progressive Enhancement | 9/10 | Full server-side HTML parity without JS across both apps and static card; only `COPY_SCRIPT` lacks `navigator.clipboard` feature detection |
| Responsive Design | 6/10 | Missing `<meta name="viewport">` in `viewer-domain` (`common.rs:323-331`) and `atproto/src/card.ts:83-85`; unstyled multi-column tables and 2-column `<dl>` risk overflow at 320px |
| Usability Heuristics | 7/10 | Strong plain-language errors, previews, and Undo, but async htmx actions (`includeIndicatorCSS:false`) and clipboard copy provide no loading or confirmation feedback |
| **Overall** | **6.4/10** (Needs Attention) | Mean of Semantic HTML, Keyboard Navigation, Screen Reader Support, Color/Contrast, Progressive Enhancement, Responsive Design, Usability Heuristics |

## Detailed Findings

### Finding 1: Missing `lang` attribute on `<html>` in `viewer-domain`
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Semantic HTML
- **WCAG:** 3.1.1 Language of Page (Level A)
- **Location:** `crates/viewer-domain/src/common.rs:262`
- **Description:** The shared `page_shell` helper renders `<html>` without a `lang` attribute. Because every route in the local viewer (`/`, `/claims`, `/claims/{cid}`, `/peer-claims`, `/project`, `/philosophy`, `/score`, `/search`, `/scrape`, `/peers`, `/philosophies`, and 404) routes through `page_shell`, no viewer page declares its language.
- **Evidence:**
  ```rust
  pub fn page_shell(title: &str, active: &str, content: Markup) -> String {
      let markup = html! {
          (DOCTYPE)
          html {
  ```
- **Impact:** Screen readers cannot reliably select the correct speech synthesizer language or pronunciation rules for page content.
- **Remediation:** Add `lang="en"` to the `html` element in `page_shell`, matching `crates/review-domain/src/views/mod.rs:57` and `atproto/src/card.ts:83`:
  ```rust
  html lang="en" {
  ```

### Finding 2: Single-character triage shortcuts hijack browser chords and cannot be disabled
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Keyboard Navigation
- **WCAG:** 2.1.4 Character Key Shortcuts (Level A)
- **Location:** `crates/review-domain/src/views/mod.rs:190-201`
- **Description:** `TRIAGE_SCRIPT` binds single-character keys (`a`, `e`, `n`, `j`, `k`) on `document` `keydown`. It only ignores events where `event.target.tagName === 'INPUT'` — it does not check modifier keys (`ctrlKey`, `metaKey`, `altKey`), does not ignore `TEXTAREA`, `SELECT`, or `isContentEditable`, and provides no mechanism to turn off or remap the single-character shortcuts.
- **Evidence:**
  ```javascript
  document.addEventListener('keydown', function (event) {
    if (event.target && event.target.tagName === 'INPUT') return;
    var key = event.key.toLowerCase();
    if (key === 'j') focus(current + 1);
    else if (key === 'k') focus(current - 1);
    else { var c = cards()[current]; var b = c && c.querySelector('[data-key="' + key + '"]'); if (b) b.click(); }
  });
  ```
- **Impact:** Pressing `Cmd+A` or `Ctrl+A` (Select All) on the review queue triggers `data-key="a"`, submitting Approve on the current card. Speech-input users who dictate words containing `a`, `e`, `n`, `j`, or `k` can accidentally approve, edit, or decline suggestions with no way to disable the shortcuts.
- **Remediation:** Bail out when `event.ctrlKey || event.metaKey || event.altKey` is set or when `event.target` is `INPUT`, `TEXTAREA`, `SELECT`, or `isContentEditable`. To satisfy WCAG 2.1.4, either require a modifier (or only activate shortcuts while focus is inside a card) or add a visible toggle to disable keyboard shortcuts.

### Finding 3: Form validation errors not programmatically linked to inputs
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Screen Reader Support
- **WCAG:** 3.3.1 Error Identification (Level A), 1.3.1 Info and Relationships (Level A)
- **Location:** `crates/review-domain/src/views/queue.rs:588-595`, `crates/review-domain/src/views/landing.rs:72-91`, `crates/review-domain/src/views/share.rs:51-75`
- **Description:** Validation error messages render as `<p role="alert">`, but none have an `id` referenced by `aria-describedby` on the offending form control, and invalid fields do not receive `aria-invalid="true"`.
- **Evidence:** In `crates/review-domain/src/views/queue.rs:588-595`:
  ```rust
  label {
      "Confidence (0.00 to 1.00) "
      input type="text" name="confidence" inputmode="decimal"
          value=(view.typed_confidence) title=(CONFIDENCE_GUIDANCE);
  }
  @if let Some(guidance) = view.guidance {
      p role="alert" { (guidance) }
  }
  ```
- **Impact:** When a screen reader user tabs back into the invalid field to correct it, the field is not announced as invalid and the error guidance is not read alongside the field label.
- **Remediation:** Give each error `<p role="alert">` a stable `id` (e.g., `id="confidence-error"`) and add `aria-invalid="true"` and `aria-describedby="confidence-error"` to the corresponding input when an error is present.

### Finding 4: Missing `<meta name="viewport">` in `viewer-domain` and `atproto` card
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Responsive Design
- **WCAG:** 1.4.10 Reflow (Level AA)
- **Location:** `crates/viewer-domain/src/common.rs:323-331`, `atproto/src/card.ts:83-85`
- **Description:** Neither `viewer-domain`'s `page_head` nor `atproto`'s `renderCard` includes a `<meta name="viewport">` tag.
- **Evidence:** In `crates/viewer-domain/src/common.rs:323-331`:
  ```rust
  pub fn page_head(title: &str) -> Markup {
      html! {
          head {
              meta charset="utf-8";
              title { (title) }
              (htmx_script())
          }
      }
  }
  ```
- **Impact:** Mobile browsers render these pages in a virtual ~980px desktop viewport, shrinking text to unreadable sizes and forcing pinch-zoom and horizontal panning.
- **Remediation:** Add `<meta name="viewport" content="width=device-width, initial-scale=1">` to both `page_head` and `renderCard` (matching `crates/review-domain/src/views/mod.rs:60`).

### Finding 5: Form input borders fail 3:1 non-text contrast in light and dark themes
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Color/Contrast
- **WCAG:** 1.4.11 Non-text Contrast (Level AA)
- **Location:** `crates/review-domain/src/views/app.css:37`, `crates/review-domain/src/views/app.css:55`, `crates/review-domain/src/views/app.css:142`
- **Description:** Text inputs, selects, and textareas use `border: 1px solid var(--border)` on `background: var(--surface)`. Because `--surface` contrasts with `--bg` at only 1.06:1 (light) and 1.10:1 (dark), the border is the sole visual boundary of the control, and `--border` fails 3:1 against both `--bg` and `--surface` in both themes.
- **Evidence:** Computed by `contrast.py`:
  - Light: `--border` (`#d9dde4`) vs `--bg` (`#f7f8fa`) = **1.28:1**; vs `--surface` (`#ffffff`) = **1.36:1** (required: 3.0:1).
  - Dark: `--border` (`#2e333c`) vs `--bg` (`#111317`) = **1.47:1**; vs `--surface` (`#1a1d23`) = **1.33:1** (required: 3.0:1).
- **Impact:** Low-vision users and users on glare-prone screens struggle to locate text inputs, selects, and textareas on landing, edit, GitHub, repos, and share pages.
- **Remediation:** Introduce a dedicated `--input-border` token with at least 3:1 contrast against `--surface` and `--bg` (for example `#767e8c` in light mode and `#6b7485` in dark mode) and apply it to `input[type="text"], select, textarea`, while keeping `--border` for purely decorative card/header dividers.

### Finding 6: Focused form input `outline` (`--accent-soft`) fails 3:1 non-text contrast
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Color/Contrast
- **WCAG:** 1.4.11 Non-text Contrast (Level AA)
- **Location:** `crates/review-domain/src/views/app.css:40`, `crates/review-domain/src/views/app.css:58`, `crates/review-domain/src/views/app.css:147-151`
- **Description:** Focused form inputs override the global `:focus-visible` outline (`var(--focus)`, 4.97:1 light / 6.83:1 dark) with `outline: 2px solid var(--accent-soft)`. While `border-color: var(--accent)` still provides a 1px >=3:1 focus change, the 2px focus outline itself is nearly invisible.
- **Evidence:** Computed by `contrast.py`:
  - Light: `--accent-soft` (`#e6effc`) vs `--bg` (`#f7f8fa`) = **1.09:1**; vs `--surface` (`#ffffff`) = **1.16:1** (required: 3.0:1).
  - Dark: `--accent-soft` (`#1d2b42`) vs `--bg` (`#111317`) = **1.31:1**; vs `--surface` (`#1a1d23`) = **1.19:1** (required: 3.0:1).
- **Impact:** Keyboard users focusing form inputs get a weaker focus cue than on buttons and links, especially on low-contrast displays.
- **Remediation:** Use `outline: 2px solid var(--focus); outline-offset: 2px;` on focused inputs (or let `:focus-visible` apply), keeping `border-color: var(--accent)`.

### Finding 7: Duplicate `id="linked-identities-heading"` and heading-level mismatch on `/search`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Semantic HTML
- **WCAG:** 1.3.1 Info and Relationships (Level A)
- **Location:** `crates/viewer-domain/src/linked_identity.rs:32`, `crates/viewer-domain/src/linked_identity.rs:131-132`, `crates/viewer-domain/src/search.rs:473-475`
- **Description:** `linked_identities_section` hardcodes `id="linked-identities-heading"` and `aria-labelledby="linked-identities-heading"` on an `<h2>`. On `/search`, `render_search_author_groups` invokes `render_linked_identities_region` inside a loop over every author group (each of which already has `<h2>Author: ...</h2>`), producing duplicate IDs and sibling `<h2>` headings instead of nested `<h3>` headings.
- **Evidence:**
  ```rust
  section aria-labelledby=(LINKED_IDENTITIES_HEADING_ID) {
      h2 id=(LINKED_IDENTITIES_HEADING_ID) { (LINKED_IDENTITIES_HEADING) }
      (body)
  }
  ```
- **Impact:** Duplicate IDs break `aria-labelledby` resolution for assistive technologies on multi-author search results, and flat `<h2>` headings distort the document outline.
- **Remediation:** Accept a unique per-author suffix (or index) for the heading `id`/`aria-labelledby` and pass the heading level (`h2` vs `h3`) from the caller.

### Finding 8: Missing `<h1>` on unlinked/reverify queue and scan-status pages; duplicate `<h1>` on in-card Approve preview
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Semantic HTML
- **WCAG:** 1.3.1 Info and Relationships (Level A), 2.4.6 Headings and Labels (Level AA)
- **Location:** `crates/review-domain/src/views/queue.rs:723-736`, `crates/review-domain/src/views/queue.rs:752-760`, `crates/review-domain/src/views/publish.rs:61-62`, `crates/review-domain/src/views/app.css:227`
- **Description:** `review_page_of_scan` renders no `<h1>` when `GithubStep::NotLinked` (without imports) or `GithubStep::NeedsReverify` is active, and `scan_status_page` has no `<h1>`. Conversely, clicking Approve on a queue card swaps `approval_preview_page`'s `.outcome` fragment (which contains `<h1>Preview before publishing</h1>`) inside `<article>` on a page that already has `<h1>Your suggestions</h1>`.
- **Evidence:** `crates/review-domain/src/views/app.css:227` styles `article .outcome h1 { font-size: var(--text-lg); }` to visually demote the second `<h1>`.
- **Impact:** Screen reader users navigating by `<h1>` find no main heading on unlinked/reverify queue states, or encounter multiple `<h1>` elements when opening inline previews.
- **Remediation:** Render `<h1>Your review queue</h1>` above the `GithubStep` match (or in each branch) and add `<h1>Scan status</h1>` to `scan_status_page`. Use `<h2>` for the preview heading when swapped into a card (or render an `<h2>` inside `.outcome` when embedded).

### Finding 9: Data tables in `viewer-domain` lack `<th scope="col">` and `<caption>`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Semantic HTML
- **WCAG:** 1.3.1 Info and Relationships (Level A)
- **Location:** `crates/viewer-domain/src/claims.rs:141-156`, `crates/viewer-domain/src/peer_claims.rs:173-189`, `crates/viewer-domain/src/score.rs:252-262`, `crates/viewer-domain/src/scrape.rs:236-245`, `crates/viewer-domain/src/traversal.rs:405-413`
- **Description:** All five data tables across `viewer-domain` emit `<th>` without `scope="col"` and omit `<caption>`.
- **Evidence:** In `crates/viewer-domain/src/claims.rs:144-148`:
  ```rust
  th { "Subject" }
  th { "Predicate" }
  th { "Object" }
  th { "Confidence" }
  th { "CID" }
  ```
- **Impact:** Screen reader users jumping between tables on `/score` or `/project` (which render multiple tables per page) lack table captions, and column header scope is not explicitly declared.
- **Remediation:** Add `scope="col"` to every column `<th>` and add a concise `<caption>` (or `aria-labelledby` pointing to the section heading) on each `<table>`.

### Finding 10: Clipboard copy control uses `<a href="#your-did">` instead of `<button type="button">`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Semantic HTML
- **WCAG:** 4.1.2 Name, Role, Value (Level A)
- **Location:** `crates/review-domain/src/views/github.rs:217`, `crates/review-domain/src/views/mod.rs:164-169`
- **Description:** The "Copy" control next to the user's DID is an anchor (`<a href="#your-did" data-copy=...>Copy</a>`) whose click handler calls `event.preventDefault()` and writes to the clipboard.
- **Evidence:**
  ```rust
  p { code id="your-did" { (session_did) } " " a href="#your-did" data-copy=(session_did) { "Copy" } }
  ```
- **Impact:** Assistive technologies announce "Copy, link" instead of "Copy, button", and Space does not activate it.
- **Remediation:** Render `<button type="button" data-copy=(session_did)>Copy DID</button>` (or inject the button only when `navigator.clipboard` is available).

### Finding 11: Missing skip link before the 9-link persistent navigation in `viewer-domain`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Keyboard Navigation
- **WCAG:** 2.4.1 Bypass Blocks (Level A)
- **Location:** `crates/viewer-domain/src/common.rs:260-271`
- **Description:** `page_shell` renders `<nav id="viewer-nav">` (9 links) before `<main id="viewer-main">` with no skip link.
- **Evidence:**
  ```rust
  body {
      (render_viewer_nav(active))
      main id=(VIEWER_MAIN_ID) {
          (content)
      }
  }
  ```
- **Impact:** Keyboard-only users must press Tab 9 times on every page load to reach `<main>`.
- **Remediation:** Add `<a href="#viewer-main" class="skip-link">Skip to main content</a>` as the first element inside `<body>` and add `tabindex="-1"` to `<main id="viewer-main">`.

### Finding 12: Focus not managed after htmx content swaps
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Keyboard Navigation
- **WCAG:** 2.4.3 Focus Order (Level A)
- **Location:** `crates/viewer-domain/src/common.rs:190-195`, `crates/viewer-domain/src/common.rs:346-360`, `crates/review-domain/src/views/queue.rs:449-456`
- **Description:** Boosted left-nav swaps (`hx-target="#viewer-main"`), tab swaps (`hx-target="#view-panel"`), and in-card Approve swaps (`hx-target="closest article" hx-swap="innerHTML"`) replace DOM subtrees without moving focus to the newly loaded content.
- **Evidence:** In `crates/review-domain/src/views/queue.rs:449-456`, submitting Approve replaces the `<article>`'s entire innerHTML, destroying the focused Approve button and dropping focus to `document.body`.
- **Impact:** Keyboard and screen reader users lose their place after activating Approve or switching viewer surfaces.
- **Remediation:** Move focus to the swapped container (`tabindex="-1"`) or its first heading/primary control on `htmx:afterSwap`.

### Finding 13: Multiple `<nav>` landmarks in `viewer-domain` lack distinguishing `aria-label`
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Screen Reader Support
- **WCAG:** 1.3.1 Info and Relationships (Level A)
- **Location:** `crates/viewer-domain/src/common.rs:191`, `crates/viewer-domain/src/common.rs:348`, `crates/viewer-domain/src/common.rs:391`, `crates/viewer-domain/src/peers.rs:116`, `crates/viewer-domain/src/score.rs:153`, `crates/viewer-domain/src/search.rs:336`, `crates/viewer-domain/src/traversal.rs:294`, `crates/viewer-domain/src/traversal.rs:341`
- **Description:** Pages in `viewer-domain` render two to three `<nav>` landmarks simultaneously (persistent sidebar nav, tab nav or "My Claims" back-nav, and pagination nav) with no `aria-label` on any of them.
- **Evidence:** `crates/viewer-domain/src/common.rs:191` (`nav id=(VIEWER_NAV_ID)`), `common.rs:348` (`nav { a ... "My Claims" ... }`), `common.rs:391` (`nav { p { ... } a ... "Previous" ... }`).
- **Impact:** Screen reader landmark menus list multiple indistinguishable "navigation" regions.
- **Remediation:** Add descriptive labels: `aria-label="Viewer sections"` on `#viewer-nav`, `aria-label="Claims view"` on `render_tab_nav`, `aria-label="Pagination"` on `render_pagination`, and `aria-label="Breadcrumb"` (or remove redundant single-link `<nav>`) on subpages.

### Finding 14: `aria-label` on repo checkboxes hides "(new since your last choice)" from screen readers
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Screen Reader Support
- **WCAG:** 4.1.2 Name, Role, Value (Level A)
- **Location:** `crates/review-domain/src/views/repos.rs:384-392`
- **Description:** Each repo checkbox sets `aria-label="Include owner/repo"` inside a wrapping `<label>` that also displays `" (new since your last choice)"` when `row.new_since_choice` is true.
- **Evidence:**
  ```rust
  label {
      input type="checkbox" name=(REPO_FIELD) value=(row.repo_id)
          aria-label=(format!("Include {}", row.full_name))
          checked[row.ticked];
      " " (row.full_name)
      @if row.new_since_choice {
          " (" (NEW_SINCE_CHOICE_MARK) ")"
      }
  }
  ```
- **Impact:** Because `aria-label` overrides the `<label>`'s text content in the accessible name, screen reader users never hear the "new since your last choice" status.
- **Remediation:** Remove the redundant `aria-label` so the wrapping `<label>` supplies the full accessible name (including the new-since-choice suffix), or include the suffix inside `aria-label`.

### Finding 15: Dynamic htmx results and clipboard copy lack live-region announcements
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Screen Reader Support
- **WCAG:** 4.1.3 Status Messages (Level AA)
- **Location:** `crates/viewer-domain/src/score.rs:122`, `crates/viewer-domain/src/scrape.rs:146`, `crates/viewer-domain/src/search.rs:297`, `crates/review-domain/src/views/mod.rs:164-169`
- **Description:** The htmx result containers `#score-results`, `#scrape-results`, and `#search-results` have no `aria-live="polite"` region for status outcomes (such as "No claims found" or "The network index is unavailable"), and `COPY_SCRIPT` updates no live region when copying a DID.
- **Evidence:** `crates/viewer-domain/src/search.rs:297`: `div id=(SEARCH_RESULTS_ID) { ... }` (no `aria-live`).
- **Impact:** Screen reader users submitting search/score/scrape forms via htmx or pressing Copy receive no spoken confirmation that results updated or text was copied.
- **Remediation:** Add `aria-live="polite"` (or a dedicated status live region) on the result containers and announce "Copied DID to clipboard" in a pre-existing `role="status"` element in `COPY_SCRIPT`.

### Finding 16: Unstyled wide tables and two-column `<dl>` risk horizontal overflow at 320px
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Responsive Design
- **WCAG:** 1.4.10 Reflow (Level AA)
- **Location:** `crates/review-domain/src/views/app.css:107`, `crates/viewer-domain/src/claims.rs:141`, `crates/viewer-domain/src/peer_claims.rs:173`, `crates/viewer-domain/src/score.rs:252`
- **Description:** `app.css:107` fixes `dl { display: grid; grid-template-columns: max-content 1fr; }` at all viewport widths, and `viewer-domain` renders 5–6 column tables containing long DIDs and CIDs with no stylesheet or responsive scroll container.
- **Evidence:** `crates/review-domain/src/views/app.css:107`: `dl { display: grid; grid-template-columns: max-content 1fr; gap: var(--space-1) var(--space-4); }`.
- **Impact:** At 320px width or 200% zoom, long DIDs/CIDs in tables and definition lists cause horizontal scrolling.
- **Remediation:** Stack `dl` to a single column below `30rem` in `app.css`, and add a lightweight responsive stylesheet (with overflow-x wrappers for data tables) to `viewer-domain`.

### Finding 17: No loading or completion feedback on async htmx actions and clipboard copy
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Usability Heuristics
- **WCAG:** N/A (Nielsen Heuristic #1: Visibility of System Status)
- **Location:** `crates/review-domain/src/views/mod.rs:63`, `crates/review-domain/src/views/mod.rs:164-169`, `crates/review-domain/src/views/queue.rs:449-456`, `crates/viewer-domain/src/search.rs:357-360`
- **Description:** `review-domain` disables htmx's default indicator CSS (`includeIndicatorCSS:false`) without defining custom `.htmx-request` loading styles in `app.css`, and `viewer-domain` has no loading indicators on `/search` or `/score` htmx requests. `COPY_SCRIPT` also gives no visual confirmation or failure fallback.
- **Evidence:** `crates/review-domain/src/views/mod.rs:63`: `meta name="htmx-config" content="includeIndicatorCSS:false";`.
- **Impact:** Users on slow networks clicking Approve, Publish, Scan, Search, or Copy cannot tell whether their action registered or is still in flight, increasing double-submit confusion.
- **Remediation:** Add `.htmx-request` / `aria-busy="true"` styling for in-flight htmx forms and update the Copy button label (plus a live status element) to "Copied" on `writeText` resolution.

### Finding 18: Missing `navigator.clipboard` feature detection in `COPY_SCRIPT`
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Progressive Enhancement
- **WCAG:** N/A (Progressive enhancement best practice)
- **Location:** `crates/review-domain/src/views/mod.rs:164-169`
- **Description:** `COPY_SCRIPT` calls `navigator.clipboard.writeText(...)` without checking `if (navigator.clipboard && navigator.clipboard.writeText)` and without catching promise rejections.
- **Evidence:**
  ```javascript
  el.addEventListener('click', function (event) {
    event.preventDefault();
    navigator.clipboard.writeText(el.getAttribute('data-copy'));
  });
  ```
- **Impact:** In non-secure contexts or browsers without Clipboard API access, clicking Copy throws an unhandled error and prevents the anchor fallback.
- **Remediation:** Feature-detect `navigator.clipboard && navigator.clipboard.writeText` before attaching the handler (or before rendering the button), and handle promise rejection gracefully.

### Finding 19: Checkbox touch targets below 24px/44px in queue cards
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Responsive Design
- **WCAG:** 2.5.5 Target Size (AAA)
- **Location:** `crates/review-domain/src/views/app.css:217-225`
- **Description:** `label.select input` is `1.1rem × 1.1rem` (~17.6px) inside `label.select` (`font-size: 0.875rem`, computed height ~21.7px), below the 44x44px AAA recommendation (and 24x24px WCAG 2.2 AA).
- **Evidence:** `crates/review-domain/src/views/app.css:225`: `label.select input { width: 1.1rem; height: 1.1rem; accent-color: var(--accent); }`.
- **Impact:** Touch and motor-impaired users may mis-tap the selection checkbox on mobile devices.
- **Remediation:** Add `min-height: 2.75rem; padding: var(--space-1) 0;` to `label.select` so the clickable label area reaches 44px height.

### Finding 20: In-card Approve preview "Back" link reloads the full queue page
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Usability Heuristics
- **WCAG:** N/A (Nielsen Heuristic #3: User Control and Freedom)
- **Location:** `crates/review-domain/src/views/publish.rs:74`
- **Description:** When Approve opens an inline preview inside a queue card via htmx, the "Back" control is a plain `<a href="/review">Back</a>` that reloads the entire page.
- **Evidence:** `crates/review-domain/src/views/publish.rs:74`: `p { a href="/review" { "Back" } }`.
- **Impact:** Dismissing one inline preview discards any other ticked selection checkboxes or open previews on the queue page.
- **Remediation:** Keep `<a href="/review">Back</a>` as the no-JS fallback and enhance it with `hx-get` to restore just that card (or preserve selection state).

## Contrast Table

All ratios computed by `scripts/contrast.py` over `crates/review-domain/src/views/app.css`. (`viewer-domain` and `atproto/src/card.ts` define no CSS colors.)

| Theme | Foreground | Background | Ratio | Required | Result | Location |
|-------|------------|------------|-------|----------|--------|----------|
| light | `--text` `#16181d` | `--bg` `#f7f8fa` | 16.71:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:35` |
| light | `--text` `#16181d` | `--surface` `#ffffff` | 17.76:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:140` |
| light | `--muted` `#5b6372` | `--bg` `#f7f8fa` | 5.69:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:108` |
| light | `--muted` `#5b6372` | `--surface` `#ffffff` | 6.05:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:36` |
| light | `--muted` `#5b6372` | `--accent-soft` `#e6effc` | 5.22:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:36` |
| light | `--accent` `#1667d9` | `--bg` `#f7f8fa` | 4.97:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:99` |
| light | `--accent` `#1667d9` | `--surface` `#ffffff` | 5.28:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:38` |
| light | `--accent-text` `#ffffff` | `--accent` `#1667d9` | 5.28:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:157` |
| light | `--alert-text` `#8a1c1c` | `--alert-bg` `#fdecec` | 8.12:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:117` |
| light | `--status-text` `#1d5e36` | `--status-bg` `#e9f6ee` | 6.98:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:118` |
| light | `--focus` `#1667d9` (outline) | `--bg` `#f7f8fa` | 4.97:1 | 3.0:1 | PASS | `crates/review-domain/src/views/app.css:102` |
| light | `--muted` `#5b6372` (`.typeahead-avatar`, decorative `aria-hidden`) | `--border` `#d9dde4` | 4.44:1 | 4.5:1 | LARGE (decorative) | `crates/review-domain/src/views/app.css:206` |
| light | `--border` `#d9dde4` (input border) | `--bg` `#f7f8fa` | 1.28:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:37` |
| light | `--border` `#d9dde4` (input border) | `--surface` `#ffffff` | 1.36:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:37` |
| light | `--accent-soft` `#e6effc` (input `:focus` outline) | `--bg` `#f7f8fa` | 1.09:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:149` |
| light | `--accent-soft` `#e6effc` (input `:focus` outline) | `--surface` `#ffffff` | 1.16:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:40` |
| dark | `--text` `#e8eaee` | `--bg` `#111317` | 15.44:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:53` |
| dark | `--text` `#e8eaee` | `--surface` `#1a1d23` | 14.02:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:140` |
| dark | `--muted` `#9aa3b2` | `--bg` `#111317` | 7.31:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:108` |
| dark | `--muted` `#9aa3b2` | `--surface` `#1a1d23` | 6.64:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:54` |
| dark | `--muted` `#9aa3b2` | `--accent-soft` `#1d2b42` | 5.59:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:54` |
| dark | `--accent` `#5b9dff` | `--bg` `#111317` | 6.83:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:99` |
| dark | `--accent` `#5b9dff` | `--surface` `#1a1d23` | 6.20:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:56` |
| dark | `--accent-text` `#0b1220` | `--accent` `#5b9dff` | 6.88:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:157` |
| dark | `--alert-text` `#ffb4b4` | `--alert-bg` `#3a1a1c` | 9.25:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:117` |
| dark | `--status-text` `#9ee0b4` | `--status-bg` `#16301f` | 9.33:1 | 4.5:1 | PASS | `crates/review-domain/src/views/app.css:118` |
| dark | `--focus` `#5b9dff` (outline) | `--bg` `#111317` | 6.83:1 | 3.0:1 | PASS | `crates/review-domain/src/views/app.css:102` |
| dark | `--border` `#2e333c` (input border) | `--bg` `#111317` | 1.47:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:55` |
| dark | `--border` `#2e333c` (input border) | `--surface` `#1a1d23` | 1.33:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:55` |
| dark | `--accent-soft` `#1d2b42` (input `:focus` outline) | `--bg` `#111317` | 1.31:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:149` |
| dark | `--accent-soft` `#1d2b42` (input `:focus` outline) | `--surface` `#1a1d23` | 1.19:1 | 3.0:1 | FAIL | `crates/review-domain/src/views/app.css:58` |

## Dimension Details

### Semantic HTML (5/10)
- **Evidence:** `crates/review-domain/src/views/mod.rs:54-73`, `crates/review-domain/src/views/queue.rs:711-760`, `crates/review-domain/src/views/github.rs:217`, `crates/review-domain/src/views/publish.rs:61-62`, `crates/viewer-domain/src/common.rs:260-271`, `crates/viewer-domain/src/linked_identity.rs:131-132`, `crates/viewer-domain/src/claims.rs:141-156`, `atproto/src/card.ts:81-87`.
- **Issues found:** Missing `lang="en"` on `<html>` across `viewer-domain` (HIGH); duplicate `id="linked-identities-heading"` and flat `<h2>` on `/search` (MEDIUM); missing/duplicate `<h1>` in `review-domain` (MEDIUM); data tables without `<th scope="col">` or `<caption>` (MEDIUM); `<a href="#your-did" data-copy>` used for an action (MEDIUM).
- **Recommendations:** Add `lang="en"` in `page_shell`, make `linked-identities-heading` IDs unique per section, normalize `<h1>` usage on queue/preview/scan-status pages, add `scope="col"` and `<caption>` to viewer tables, and convert the Copy link to a `<button type="button">`.

### Keyboard Navigation (6/10)
- **Evidence:** `crates/review-domain/src/views/mod.rs:190-201`, `crates/review-domain/src/views/handle.js:96-104`, `crates/review-domain/src/views/app.css:102`, `crates/viewer-domain/src/common.rs:190-200`, `crates/viewer-domain/src/common.rs:260-271`.
- **Issues found:** `TRIAGE_SCRIPT` single-key shortcuts lack modifier guards (breaking `Ctrl+A`/`Cmd+A`), non-input guards, and a disable/remap control (HIGH); no skip link before the 9-link viewer nav (MEDIUM); focus not managed on htmx swaps (MEDIUM).
- **Recommendations:** Guard modifier keys and editable elements in `TRIAGE_SCRIPT` and add a shortcut opt-out; add a skip link to `viewer-domain`'s `page_shell`; restore or move focus on `htmx:afterSwap`.

### Screen Reader Support (5/10)
- **Evidence:** `crates/review-domain/src/views/queue.rs:588-595`, `crates/review-domain/src/views/landing.rs:72-94`, `crates/review-domain/src/views/share.rs:51-75`, `crates/review-domain/src/views/repos.rs:384-392`, `crates/review-domain/src/views/handle.js:41-56`, `crates/viewer-domain/src/common.rs:191-399`, `crates/viewer-domain/src/search.rs:297`.
- **Issues found:** Form validation errors not linked via `aria-describedby`/`aria-invalid` (HIGH); multiple `<nav>` landmarks lack `aria-label` (MEDIUM); `aria-label` on repo checkboxes hides "new since your last choice" (MEDIUM); htmx result regions and Copy lack live-region announcements (MEDIUM).
- **Recommendations:** Wire `aria-invalid="true"` and `aria-describedby` on all validated form inputs; label every `<nav>` landmark in `viewer-domain`; drop the overriding `aria-label` on repo checkboxes; add `aria-live="polite"` to async result regions and copy feedback.

### Color/Contrast (7/10)
- **Evidence:** `crates/review-domain/src/views/app.css:11-66`, `crates/review-domain/src/views/app.css:99-162`, `crates/review-domain/src/views/app.css:206`.
- **Issues found:** Input borders (`--border`: 1.28–1.47:1) and focused input outlines (`--accent-soft`: 1.09–1.31:1) fail 3:1 non-text contrast in both light and dark themes (two MEDIUM findings). All text pairs pass 4.5:1 in both themes.
- **Recommendations:** Add a >=3:1 `--input-border` token for form controls and use `var(--focus)` for focused input outlines.

### Progressive Enhancement (9/10)
- **Evidence:** `crates/review-domain/src/views/mod.rs:164-183`, `crates/review-domain/src/views/handle.js:5`, `crates/viewer-domain/src/common.rs:189-200`, `atproto/src/card.ts:20-21`.
- **Issues found:** `COPY_SCRIPT` calls `navigator.clipboard.writeText` without feature detection or error handling (LOW). All core navigation, forms, and content work without JavaScript, and there are no unguarded animations.
- **Recommendations:** Feature-detect `navigator.clipboard` before wiring the Copy button.

### Responsive Design (6/10)
- **Evidence:** `crates/review-domain/src/views/mod.rs:60`, `crates/review-domain/src/views/app.css:87-107`, `crates/review-domain/src/views/app.css:217-225`, `crates/viewer-domain/src/common.rs:323-331`, `atproto/src/card.ts:83-85`.
- **Issues found:** Missing `<meta name="viewport">` in `viewer-domain` and `atproto` card (HIGH); wide unstyled tables in `viewer-domain` and fixed 2-column `dl` grid in `app.css` risk overflow at 320px (MEDIUM); queue selection checkbox target under 24px/44px (LOW).
- **Recommendations:** Add `<meta name="viewport" content="width=device-width, initial-scale=1">` to `viewer-domain` and `atproto/src/card.ts`; collapse `dl` to one column on narrow screens; add responsive table scrolling to `viewer-domain`; increase `label.select` tap target height.

### Usability Heuristics (7/10)
- **Evidence:** `crates/review-domain/src/views/mod.rs:63`, `crates/review-domain/src/views/mod.rs:164-169`, `crates/review-domain/src/views/publish.rs:57-78`, `crates/review-domain/src/views/queue.rs:604-613`, `crates/review-domain/src/views/settings.rs:32-49`.
- **Issues found:** No loading indicators on async htmx requests (`includeIndicatorCSS:false` with no custom styles) and no feedback on clipboard copy (MEDIUM); in-card Approve preview "Back" reloads the full page (LOW). Error messages, confirmation previews, and Undo are strong.
- **Recommendations:** Style `.htmx-request` / `aria-busy` for async forms, add "Copied" feedback to `COPY_SCRIPT`, and allow closing an inline preview without full-page reload.

## Top Action Items (by impact, up to 5)

1. [HIGH] Guard modifier keys and editable elements in `TRIAGE_SCRIPT` and add a shortcut opt-out (WCAG 2.1.4) -- `crates/review-domain/src/views/mod.rs:190-201`
2. [HIGH] Add `lang="en"` and `<meta name="viewport" content="width=device-width, initial-scale=1">` to `viewer-domain` `page_shell`/`page_head` (and viewport to `atproto/src/card.ts`) -- `crates/viewer-domain/src/common.rs:262`, `crates/viewer-domain/src/common.rs:323-331`, `atproto/src/card.ts:83-85`
3. [HIGH] Link form validation `<p role="alert">` messages to inputs with `aria-describedby` and `aria-invalid="true"` -- `crates/review-domain/src/views/queue.rs:588-595`, `crates/review-domain/src/views/landing.rs:72-91`, `crates/review-domain/src/views/share.rs:51-75`
4. [MEDIUM] Raise form input border contrast (`--border` 1.28–1.47:1 -> >=3:1) and use `var(--focus)` for focused input outlines -- `crates/review-domain/src/views/app.css:37`, `crates/review-domain/src/views/app.css:55`, `crates/review-domain/src/views/app.css:142-151`
5. [MEDIUM] Add skip link, unique `aria-label` on `<nav>` landmarks, unique `linked-identities-heading` IDs, and `<th scope="col">` + `<caption>` across `viewer-domain` -- `crates/viewer-domain/src/common.rs:191-271`, `crates/viewer-domain/src/linked_identity.rs:131-132`

## Reference

Based on [Fundamentals of Software Accessibility](https://jeffbailey.us/blog/2025/11/30/fundamentals-of-software-accessibility/), [Fundamentals of Software Usability](https://jeffbailey.us/blog/2026/01/01/fundamentals-of-software-usability/), [Fundamentals of Color and Contrast](https://jeffbailey.us/blog/2025/12/05/fundamentals-of-color-and-contrast/), and guidance from https://jeffbailey.us/categories/fundamentals/
