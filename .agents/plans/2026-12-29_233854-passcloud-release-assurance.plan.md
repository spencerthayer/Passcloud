---
name: Passcloud release assurance
overview: Require independent security review, automated fuzzing, and verifiable release artifacts before recommending Passcloud for primary use. Pilot one bounded formal check without making formal verification a release gate.
todos:
  - id: prepare-review
    content: Prepare the independent review packet and acceptance criteria
    status: pending
    dependencies: []
  - id: pin-fuzz-tools
    content: Pin fuzzing tools and smoke all four existing targets
    status: pending
    dependencies: []
  - id: map-release-targets
    content: Map distribution targets and define reproducibility boundaries
    status: pending
    dependencies: []
  - id: automate-fuzzing
    content: Run parser fuzzing in pull request and scheduled CI
    status: pending
    dependencies: [pin-fuzz-tools]
  - id: pin-release-inputs
    content: Pin release toolchains and add unsigned candidate builds
    status: pending
    dependencies: [map-release-targets]
  - id: obtain-review
    content: Obtain and record a scoped independent review
    status: pending
    dependencies: [prepare-review]
  - id: reproduce-payloads
    content: Compare independent builds of the candidate payloads
    status: pending
    dependencies: [pin-release-inputs]
  - id: verify-offline-bundle
    content: Verify the offline bundle against a signed checksum manifest
    status: pending
    dependencies: [reproduce-payloads]
  - id: verify-platform-signing
    content: Prove platform signing and notarization on candidate packages
    status: pending
    dependencies: [reproduce-payloads]
  - id: pilot-kani
    content: Check production attachment chunk arithmetic with one Kani harness
    status: pending
    dependencies: [prepare-review, automate-fuzzing, pin-release-inputs]
  - id: close-review-findings
    content: Resolve findings and record independent review disposition
    status: pending
    dependencies: [obtain-review]
  - id: decide-release-readiness
    content: Reconcile candidate evidence and record a readiness verdict
    status: pending
    dependencies: [automate-fuzzing, verify-offline-bundle, verify-platform-signing, close-review-findings]
isProject: true
---

# Passcloud release assurance

**Goal:** Establish evidence that supports recommending a specific Passcloud release for primary use. Do not publish anything from this plan.

**Architecture:** Three independent release gates: review of the design and its implementation, parser fuzzing in CI, and signed artifacts linked to reproducible builds. Run one bounded check over production Rust after these workstreams are underway; its result is diagnostic, not a release condition.

**Tech stack:** Rust/Cargo, `cargo-fuzz`/libFuzzer, GitHub Actions, Node/Vite, Tauri, platform signing tools, Kani. Use the existing builds and vectors, not a separate verifier-friendly application.

## Current context and assumptions

- **Observed:** `.github/workflows/check.yml` runs native checks on macOS, Windows, and Linux; WASM checks; dependency audits; and the independent `npm run verify-vectors`. It has no fuzz job. `fuzz/Cargo.toml` registers `header`, `import`, `item`, and `text` as four targets in a separate workspace.
- **Observed:** `docs/threat-model.md` says there has been no independent security review and calls for signed/notarized artifacts, pinned toolchains, reproducible builds with published hashes, and an independently verifiable offline bundle. `docs/v4-spec.md` also requires Intel macOS before public download. `crates/passcloud-desktop/tauri.conf.json` configures ad hoc macOS signing (`-`); ordinary CI is not evidence of Developer ID signing.
- **Observed:** `package.json` already has `build`, `build:ext`, `app`, and `ios`; `scripts/build-wasm.ts` pins `wasm-bindgen-cli` to the library version in `Cargo.lock`. Existing npm/Rust dependencies are locked. Release toolchain and environment pins are separate from lockfiles.
- **Assumptions to confirm:** Which channels are part of the intended public release, who owns signing identities, and whether an independent reviewer is available. macOS (Intel and Apple Silicon) and the offline web bundle are mandatory in the initial matrix. Inventory CLI, extension, hosted PWA, and iOS separately; any channel offered to users needs channel-specific evidence. A channel with missing evidence is not ready; do not silently drop it from the intended release.
- **Non-goals:** No new crypto primitives, vault format changes, security claim expansion, whole-app proof, production deploy, release tag, PR merge, or paid engagement. Tests, vectors, a formal model, and self-review do not substitute for independent review. Use only synthetic fixture material.

## Execution contract

Once implementation is explicitly authorized, use this plan as the primary record. Repeat **read current state → check → record → correct the plan → act → revalidate → close the time log → checkpoint**:

1. Reconcile actual branch, working tree, tools, candidate SHA, and external approvals with the checkpoint. Preserve unrelated edits. Select a todo whose parents are all `completed`. Start it in both YAML and the diagram.
2. Before taking any action that depends on a check, save its timestamp, task, commit/environment/toolchain, expected result, actual result, verdict (`pass`, `fail`, `inconclusive`, `not applicable`), and sanitized evidence reference. A deliberate negative test counts only if it failed for the intended reason. Save failures too.
3. When evidence contradicts an assumption, write a decision in the log and update the active steps, dependencies, expected results, and acceptance criteria in place. Preserve old evidence as superseded. Reopen invalidated tasks and dependent checks; synchronize YAML, diagram, and checkpoint in the same edit. Do not erase an obligation to obtain a pass.
4. Make the smallest authorized, reversible correction. If the same failure yields no new evidence, change the diagnostic approach. Record missing prerequisites, defer only the blocked action, and continue independent tasks. A rewritten plan cannot grant credentials, authorize outside contact or production effects, or expand scope. If the plan cannot be saved, stop dependent mutations until state can be recorded.
5. Rerun affected checks after the final edit. Do not rerun unrelated work or repeat past mutations to reconstruct evidence. Close the work span as specified below before another task or before yielding. Reconcile a final checkpoint with the actual state and give the next concrete action, including when blocked.

## Execution checkpoint

- **Phase:** Planning only; no product changes, implementation checks, outside contact, or release actions performed.
- **Branch:** `master` was the current branch when planned. Reconcile any explicit working branch choice before the first product commit and update the time-log header then, not after the first product commit.
- **Active task:** None. All tasks pending.
- **Last confirmed:** Source/config inspection recorded below. No review, fuzz run, formal proof, signing, or deterministic build has been verified.
- **Open prerequisites:** Independent reviewer, approved artifact access, Developer ID and notarization authorization, and independent builds for the actual release matrix.
- **Next action once authorized:** Start `prepare-review`, `pin-fuzz-tools`, and `map-release-targets`; start with the review packet because outside turnaround is on the release path.
- **Time log:** `.agents/plans/2026-12-29_233854-passcloud-release-assurance.plan.json`; latest entry `planning`, ended `23:43` local time. No execution entries.

## Task dependency graph

```mermaid
flowchart TD
  subgraph review [Independent review]
    prepare_review["☐ prepare-review<br/>Prepare the independent review packet and acceptance criteria"]
    obtain_review["☐ obtain-review<br/>Obtain and record a scoped independent review"]
    close_review_findings["☐ close-review-findings<br/>Resolve findings and record independent review disposition"]
  end
  subgraph fuzz [Parser fuzzing]
    pin_fuzz_tools["☐ pin-fuzz-tools<br/>Pin fuzzing tools and smoke all four existing targets"]
    automate_fuzzing["☐ automate-fuzzing<br/>Run parser fuzzing in pull request and scheduled CI"]
  end
  subgraph artifacts [Release integrity]
    map_release_targets["☐ map-release-targets<br/>Map distribution targets and define reproducibility boundaries"]
    pin_release_inputs["☐ pin-release-inputs<br/>Pin release toolchains and add unsigned candidate builds"]
    reproduce_payloads["☐ reproduce-payloads<br/>Compare independent builds of the candidate payloads"]
    verify_offline_bundle["☐ verify-offline-bundle<br/>Verify the offline bundle against a signed checksum manifest"]
    verify_platform_signing["☐ verify-platform-signing<br/>Prove platform signing and notarization on candidate packages"]
  end
  subgraph closeout [Pilot and readiness]
    pilot_kani["☐ pilot-kani<br/>Check production attachment chunk arithmetic with one Kani harness"]
    decide_release_readiness["☐ decide-release-readiness<br/>Reconcile candidate evidence and record a readiness verdict"]
  end
  prepare_review -->|scope and candidate| obtain_review
  obtain_review -->|independent findings| close_review_findings
  pin_fuzz_tools -->|fuzz binaries run| automate_fuzzing
  map_release_targets -->|target inputs| pin_release_inputs
  pin_release_inputs -->|pinned candidate| reproduce_payloads
  reproduce_payloads -->|matching web payloads| verify_offline_bundle
  reproduce_payloads -->|matching native payloads| verify_platform_signing
  prepare_review -->|review scope ready| pilot_kani
  automate_fuzzing -->|fuzz controls running| pilot_kani
  pin_release_inputs -->|release controls underway| pilot_kani
  automate_fuzzing -->|candidate fuzz evidence| decide_release_readiness
  verify_offline_bundle -->|offline verification| decide_release_readiness
  verify_platform_signing -->|signed artifact evidence| decide_release_readiness
  close_review_findings -->|review closed| decide_release_readiness
  classDef evidence fill:#ede9fe,stroke:#7c3aed,color:#111827
  classDef data fill:#fee2e2,stroke:#dc2626,color:#111827
  classDef runtime fill:#ffedd5,stroke:#ea580c,color:#111827
  classDef gate fill:#111827,stroke:#f59e0b,color:#f8fafc
  class prepare_review,map_release_targets,close_review_findings evidence
  class pin_fuzz_tools,automate_fuzzing,pin_release_inputs,pilot_kani data
  class obtain_review,reproduce_payloads,verify_offline_bundle,verify_platform_signing runtime
  class decide_release_readiness gate
  style review fill:#f5f3ff,stroke:#7c3aed,color:#111827
  style fuzz fill:#fff7f7,stroke:#dc2626,color:#111827
  style artifacts fill:#fff7ed,stroke:#ea580c,color:#111827
  style closeout fill:#f8fafc,stroke:#111827,color:#111827
```

## Tasks

### Task 1: prepare-review

**Objective:** Make the independent review specific enough to commission and close. Read `docs/cryptography.md`, `docs/threat-model.md`, `docs/sync.md`, `docs/v4-spec.md`, and `crates/passcloud-core/src/{profile,kmac,encode,seal,session,store,archive}.rs`. Store the sanitized scope in this plan; put public verification and release instructions in the proposed `docs/release-assurance.md`, not raw reviewer material.

1. Record `git rev-parse HEAD` as the initial review baseline. Inventory the Standard and High Security derivation and recovery flows; vault key lifecycle and encryption-library integration; versioning and encoding; import/recovery and authenticated storage; and how native, WASM, and extension boundaries affect claims. Explicitly distinguish authenticated contents from freshness, including fresh devices, and review release trust and zeroization limitations. Review design choices and functional correctness against standard algorithms; do not propose new primitive analysis.
2. Specify the expected deliverable: reviewer independence and relevant design/implementation experience, exact commit and platforms covered, explicit exclusions, severity and remediation, and a re-review policy for security-sensitive changes. List unresolved claims as questions. Collect baseline evidence using `cargo test --locked -p passcloud-core --test vectors` and `npm run verify-vectors` after `npm ci` if needed. Both should pass; neither is audit evidence. Identify who can approve the scope and sharing.
3. **Close:** Follow the Time log order. No product diff means `commits: []`.

### Task 2: pin-fuzz-tools

**Objective:** Exercise the actual parser fuzz binaries with reproducible setup. Use `fuzz/Cargo.toml`, `fuzz/Cargo.lock`, and `fuzz/fuzz_targets/{header,import,item,text}.rs`. Record exact tested nightly and `cargo-fuzz` versions for Task 4; do not change stable release tooling for fuzzing.

1. On Linux, select a dated compatible nightly and `cargo-fuzz` release; write the literal version pins into the plan before running. With `FUZZ_NIGHTLY` (e.g. `nightly-YYYY-MM-DD`) and `CARGO_FUZZ_VERSION` set to those recorded pins, run `rustup toolchain install "$FUZZ_NIGHTLY" --profile minimal`, `cargo install --locked cargo-fuzz --version "$CARGO_FUZZ_VERSION"`, and `cargo +"$FUZZ_NIGHTLY" fuzz list`. Check the exact four names; reject a missing, skipped, or silently renamed target.
2. Run `for t in header import item text; do cargo +"$FUZZ_NIGHTLY" fuzz run "$t" -- -runs=100 -timeout=10 || exit 1; done`. Expect successful initialization and iterations for each. Keep only sanitized evidence; a crash, setup failure, or timeout is not green. Fix tool compatibility without altering parser behavior to suppress findings.
3. **Close:** Follow the Time log order. Log even if this slice only established tool versions.

### Task 3: map-release-targets

**Objective:** Define exactly what is compared and distributed before adding build machinery. Read `.github/workflows/check.yml`, `package.json`, `Cargo.toml`, `Cargo.lock`, `package-lock.json`, `scripts/build-wasm.ts`, `vite.config.ts`, `vite.ext.config.ts`, and `crates/passcloud-desktop/tauri.conf.json`. Start `docs/release-assurance.md` with the public verification contract as part of execution.

1. Record channel, supported target, command, payload tree/file, distribution package, OS/SDK/toolchain inputs, signer, and verification command. Include macOS `aarch64-apple-darwin` and `x86_64-apple-darwin` (or a universal app verified to contain both slices), plus web/WASM. Reconcile CLI, extension, hosted web, and iOS with intended distribution; record open choices without equating source-build support with signed artifacts.
2. Compare the actual unsigned binaries, assets, and package contents. For signed artifacts, compare the pre-signing payload, retain its manifest in trusted build records, and separately verify platform identity and the exact distributed bytes. Signatures, notarization timestamps, and outer package metadata need not be byte-identical; no broad file exclusions or post-hoc normalization that hides mismatches in shipped executable content. Publication must bind version, target, source commit, and artifact bytes.
3. **Close:** Follow the Time log order.

### Task 4: automate-fuzzing

**Objective:** Run all existing targets on PRs and on a schedule. Create `.github/workflows/fuzz.yml`; keep all existing `check.yml` jobs. Only add synthetic corpus files under `fuzz/` if a target needs a minimal seed and the existing repository ignore policy allows tracking it deliberately.

1. Make the workflow use the literal pins from Task 2 and pinned action commits. Run on pull requests and a schedule; permit a manual non-publishing rehearsal. Use a read-only workflow token, no signing secrets, `persist-credentials: false`, and no `pull_request_target`. Do not restore mutable PR corpora into trusted runs.
2. Use one job per target and bound both per-input time and job time. Start with `cargo +"$FUZZ_NIGHTLY" fuzz run "$TARGET" -- -max_total_time=30 -timeout=10` for a PR and the same command with `-max_total_time=300` for the scheduled job. Confirm the job gets past build/setup and actually fuzzes. A crash or resource timeout fails the job; preserve only approved synthetic crash artifacts with short retention. Confirm failure propagation with a temporary synthetic failure in a disposable validation checkout, then remove it before final validation.
3. Re-run all four commands with the PR budgets; expect successful runs on every target. Check the workflow with `actionlint .github/workflows/fuzz.yml`. When a hosted CI run is authorized/available, require all target logs and prerequisites for the candidate; local green alone does not satisfy the hosted gate. Record scheduled workflow configuration and rehearse its longer branch through a manual non-publishing run or the first scheduled run.
4. **Close:** Follow the Time log order.

### Task 5: pin-release-inputs

**Objective:** Produce repeatable unsigned builds under a pinned environment without changing the release trust model. Add `rust-toolchain.toml` for the validated release Rust version, `.node-version` for an exact Node version, and `.github/workflows/release-check.yml` for non-publishing build rehearsal. Update `docs/release-assurance.md` with required per-target environment details. Keep lockfiles unless a verified compatibility fix requires changing one.

1. Resolve literal tool versions from successful current builds, not from minimum supported versions. Pin Rust, Node/npm, macOS/Xcode/SDK build IDs (or verify exact versions and fail closed on mismatch), and used actions by commit. Validate with `rustc -Vv`, `node --version`, `npm --version`, `xcodebuild -version`, and `xcrun --sdk macosx --show-sdk-build-version` on relevant runners. Reject a deliberately mismatched expected version in the rehearsal, then restore the pin and rerun. Keep independent pins for nightly fuzzing and Kani.
2. Preserve `npm ci` and Cargo `--locked` across the release graph. Validate the WASM pin with `npm run build` and `npm run verify-vectors`. For macOS build the executable payload before Developer ID signing with `npm run app -- --no-bundle --target aarch64-apple-darwin` and the same for `x86_64-apple-darwin` on a matching SDK; inspect binaries with `lipo -archs`. Confirm effective native Cargo locked mode in the build invocation; pass Cargo `--locked` through or use the explicit pinned Cargo build recipe if the wrapper cannot guarantee it. Fail the rehearsal on tracked lockfile drift (`git diff --exit-code -- Cargo.lock package-lock.json`). Build each additional intended channel with the pinned command in the matrix.
3. Run `actionlint .github/workflows/release-check.yml` and the affected build commands. Expect exit 0, correct target and version, and no publishing or signing effects. If a hosted runner can't guarantee the pinned SDK, use an approved builder with exact recorded inputs; never fall back to floating `latest` as reproducibility evidence.
4. **Close:** Follow the Time log order.

### Task 6: obtain-review

**Objective:** Obtain genuinely independent evidence. Use Task 1's packet and this plan's evidence log; do not commit private reports.

1. Ask the owner at the external-action boundary to authorize the reviewer, scope, access, and any spend. The owner engages them or expressly authorizes sending the sanitized packet; no real vaults, master passwords, recovery secrets, signing credentials, or sensitive raw artifacts. An internal check may improve the packet but cannot close this task.
2. Verify receipt of the independent report, reviewer independence, covered source SHA and platforms, and its exclusions. Capture finding IDs, severity, and an approved restricted reference in this plan. If no reviewer or inadequate scope, record the missing prerequisite and continue other work. Do not report a pass while waiting.
3. **Close:** Follow the Time log order. Pending external evidence is not a completed task; still log the span.

### Task 7: reproduce-payloads

**Objective:** Demonstrate independent agreement over candidate payloads prior to signing. Extend `.github/workflows/release-check.yml`; create `scripts/release-payload-manifest.sh` for stable relative path, size/mode where relevant, and SHA-256 inventory, and document the comparison in `docs/release-assurance.md`.

1. Run Task 5's target-matched build commands twice from clean checkouts of the same SHA in different paths on independent pinned builders. Set `SOURCE_DATE_EPOCH` from `git show -s --format=%ct "$CANDIDATE_SHA"` and use deterministic ordering, metadata, and path remapping only where diagnostics show a mismatch. Do not compare against the developer's stale `dist/` or rely on a shared build-output cache.
2. With `PAYLOAD_A` and `PAYLOAD_B` set to the equivalent trees from the two jobs, run `bash scripts/release-payload-manifest.sh "$PAYLOAD_A" > "$CHECK_DIR/a.sha256"` and likewise for `b.sha256`; require `cmp "$CHECK_DIR/a.sha256" "$CHECK_DIR/b.sha256"` for each target. Before finalizing, change one synthetic payload byte and show comparison fails. Account for executable modes and symlink targets for bundle trees; fail on unsupported manifest paths instead of following links or silently ignoring entries. If reproducibility differs, identify the exact path and build input before changing the recipe and rerun only the affected targets.
3. Capture both runner environments, source SHA, manifests, and comparison outcome. A reproducible web build alone does not count as macOS or other channel reproducibility.
4. **Close:** Follow the Time log order.

### Task 8: verify-offline-bundle

**Objective:** Deliver a locally usable web bundle whose authenticity does not depend on the hosted PWA. Extend `.github/workflows/release-check.yml`; add `scripts/package-offline.sh` and public instructions in `docs/release-assurance.md`.

1. Package Task 7's `dist/` into a deterministic archive with explicit order, mode, and timestamp rules. Include all local WASM/JS/assets and serving instructions; use localhost HTTP where worker/secure-context behavior requires it. With `CHECK_DIR` and `CANDIDATE_SHA` set, implement `bash scripts/package-offline.sh dist "$CHECK_DIR/passcloud-offline.tar.gz" "$CANDIDATE_SHA"` and verify matching archive bytes from both clean builds. Check the archive file list against the verified payload; no external-origin runtime assets or update dependency for this mode.
2. Have the authorized maintainer sign a `SHA256SUMS` manifest for the offline bundle that binds the archive to the candidate metadata. At the final join, the authorized maintainer signs the aggregate manifest for the exact final artifacts, including the post-signing native packages. Use established signing tooling. Default example: `ssh-keygen -Y verify -f "$TRUSTED_ALLOWED_SIGNERS" -I "$RELEASE_SIGNER" -n passcloud-release -s SHA256SUMS.sig < SHA256SUMS` then `shasum -a 256 -c SHA256SUMS` in the artifact directory. Pin the trust key/fingerprint through a channel independent of the download host and document how to acquire it before disconnecting. An ephemeral rehearsal signature tests the recipe only; it cannot satisfy the candidate gate.
3. From a clean disconnected machine or isolated browser network, verify signature and hashes before extraction; serve only the extracted bundle at localhost. Create a synthetic vault, unlock it, add a record, reload, reopen, and verify the record is available with zero non-loopback requests. Verify negative cases using a wrong trusted key, a changed manifest, and a changed archive; each must be rejected before use. Record artifact hashes and observable browser evidence. `decide-release-readiness` verifies the aggregate manifest, not merely the web checksum.
4. **Close:** Follow the Time log order.

### Task 9: verify-platform-signing

**Objective:** Verify production-equivalent signing of the same candidate payload, not a developer ad hoc build. Use `crates/passcloud-desktop/tauri.conf.json`, `.github/workflows/release-check.yml`, and `docs/release-assurance.md`.

1. Add a manual, protected-environment signing entry for approved inputs only. Keep any Developer ID identity and notarization credentials out of PR/unsigned jobs, outputs, and the plan. Confirm with the owner immediately before any external submission; no production signing or notarization access is assumed. Do not label an unsigned or ad hoc artifact as ready.
2. Pass the verified payload to the platform signing/package step without a silent rebuild. On each macOS app (or both slices of a universal app) verify `codesign --verify --deep --strict --verbose=2 "$APP"`, `codesign -dv --verbose=4 "$APP"`, and `lipo -archs "$APP/Contents/MacOS/$EXECUTABLE"` with `APP` and `EXECUTABLE` resolved from the package. Check the expected Developer ID TeamIdentifier and hardened runtime. On the exact distributed notarized unit run `xcrun stapler validate "$NOTARIZED_ARTIFACT"` and assess the extracted app with `spctl --assess --type execute --verbose=4 "$APP"`; require Apple acceptance and verify on a clean supported Mac. Record notarization status, candidate SHA, signed SHA-256, and target. Check payload lineage before sign, not bit equality with the signed bundle.
3. Reject an ad hoc candidate via the same verification gate and verify that it fails for identity/notarization, not because a package path was missing. Apply the intended channel's store/package identity checks for any additional native/store output with authorized access. Unavailable credentials or Apple acceptance remain blockers, not waivers.
4. **Close:** Follow the Time log order.

### Task 10: pilot-kani

**Objective:** Check one small safety invariant on production Rust without a second implementation. Use `crates/passcloud-core/src/attachments.rs` (`chunk_count`, `chunk_len`, `MAX_ATTACHMENT`) and `crates/passcloud-core/tests/attachments.rs`. Add an isolated non-release-gating job in `.github/workflows/kani.yml` if the pinned pilot is maintainable. Register `cfg(kani)` in the workspace Rust lint configuration in `Cargo.toml` if needed; do not weaken `-D warnings`.

1. Select and record an exact tested [Kani version](https://model-checking.github.io/kani/install-guide.html). Install with `cargo install --locked kani-verifier --version "$KANI_VERSION"` and `cargo kani setup`. Add one `#[cfg(kani)]` proof harness, `attachment_chunk_layout`, next to the real functions. Quantify symbolic `size <= MAX_ATTACHMENT` (including zero) and an index in the production count. Assert zero gives one empty chunk; positive sizes give the minimal positive count with enough capacity; valid chunk starts/lengths stay within the declared size, non-final chunks are full, and the final chunk ends exactly at `size`. Use wide independent arithmetic for the expected offsets. Do not assume these conclusions or stub the functions. No unrolling of entire attachments is needed.
2. Run `cargo kani -p passcloud-core --harness attachment_chunk_layout`. First check sensitivity using a temporary wrong expectation on a reachable boundary (e.g. assert that size zero requires two chunks); require a counterexample, restore the correct property, and require `VERIFICATION:- SUCCESSFUL` with no failed, unwinding, or undetermined checks. Run `cargo test --locked -p passcloud-core --test attachments` and `cargo clippy --locked -p passcloud-core --all-targets -- -D warnings`. For a checked-in job, validate with `actionlint .github/workflows/kani.yml`. Record host/version/domain and avoid any claim about allocators, parsing, IO, WASM execution, or cryptography.
3. If sync, rather than arithmetic, is the primary assurance question when this task starts, revise this task and graph in place to a TLA+/TLC pilot instead of doing both. Model two devices that can receive delayed/reordered edits and deletion using `docs/sync.md` and `crates/passcloud-core/src/merge.rs`; check that a stale edit cannot resurrect an item on a device that already knows the deletion under the documented ordering. Include a fresh-device trace outside that invariant. Run `java -jar "$TLA2TOOLS_JAR" -config formal/sync.cfg formal/sync.tla` with pinned TLC and `cargo test --locked -p passcloud-app --test sync` for corresponding production behavior. Require a non-vacuous design-level finite model result and record that it does not verify Rust. If neither pilot verifies, record its blocker without promoting this task to a release gate. A real product bug found by either pilot still goes through normal release triage.
4. **Close:** Follow the Time log order.

### Task 11: close-review-findings

**Objective:** Close the review gate on the intended candidate. Use the finding ledger/report reference from Task 6 and the narrow regression checks for each affected module. Files for remediation depend on the report; scope and task DAG must be updated before edits.

1. Record disposition per finding. Split actual remediation into small tasks: explicit functional assumption, a regression that fails for the intended reason when safe, smallest fix, and scoped check on final files. Likely test commands by surface: `cargo test --locked -p passcloud-core --test vault`, `--test vectors`, or `--test properties` with the same prefix, and `cargo test --locked -p passcloud-app --test sync`. Run `npm run verify-vectors` when documented output compatibility is affected. Record intended migrations or spec changes for owner approval rather than silently changing existing outputs. No exploit development or cryptanalytic work in this plan.
2. Require independent re-review of security-relevant changes since the reviewed SHA and closure of critical/high and any release-blocking findings. For remaining items, record severity, rationale, owner, and explicit owner acceptance without downgrading findings to make the gate pass. Missing independent evidence leaves this task open. If a fix invalidates candidate build, fuzz, or signing evidence, reopen the affected tasks, preserve previous results as superseded, and revalidate at the new SHA.
3. **Close:** Follow the Time log order.

### Task 12: decide-release-readiness

**Objective:** Produce a ready/not-ready verdict for one candidate and channel matrix. Update this plan and, only with supporting evidence, the public claims in `docs/release-assurance.md`, `docs/threat-model.md`, and `readme.md`.

1. Match `git rev-parse "$CANDIDATE_SHA"` to reviewed scope (or independently approved delta), CI run SHA, payload comparisons, authorization records, and final artifact metadata. Verify the exact distributed native and offline artifacts against the final signed `SHA256SUMS`, with signing identity and manifest trust anchor from separate trusted sources. Require prepared publication files/commands and documented trust-bootstrap instructions; do not publish them on this task's authority. Consumers must be able to obtain and verify the hashes before channels are recommended for primary use.
2. Require all four fuzz targets and existing required CI jobs green for this candidate; require non-release-state local workflows to be supported by real candidate evidence where CI is part of the gate. Treat audit exclusions and unsupported delivery channels explicitly. Kani/TLC is tracked separately and cannot substitute for any gate. Report `not ready` with missing evidence if any acceptance condition is unmet; a blocked prerequisite cannot be marked complete to start this join.
3. **Close:** Follow the Time log order. Record the next authorized action; no publish, tag, deployment, merge, or claim of available verified downloads here.

## Acceptance criteria

- **Review:** Independent report dated and tied to a commit/scope. Material changes reconciled with reviewer; no unresolved critical/high or otherwise release-blocking finding. Residual risk and exclusions accepted and documented.
- **Fuzzing:** All four existing targets actually run in bounded PR and scheduled modes; CI cannot pass a failed or skipped target. Hosted candidate evidence and scheduled-mode rehearsal are available.
- **Build integrity:** Every intended candidate channel maps exact source and toolchain/SDK to matching independent unsigned payloads. Public macOS packages include both required architectures and pass Developer ID, notarization, and Gatekeeper checks. Additional offered channels pass their own distribution checks.
- **Offline verification:** Deterministic bundle and all final artifacts have independently verifiable signed hashes. Clean offline use works, and altered artifacts, altered manifests, and untrusted signers are rejected. Publication evidence must exist before any public readiness claim; publishing itself requires separate authorization.
- **Pilot:** A scoped Kani (or justified TLC) result with domain, tool version, evidence, and limitations recorded separately. No release claim relies on it, and any product defect it reveals gets triaged on its own severity.

## Evidence and decisions log

- **E0 / planning / source inspection:** `.github/workflows/check.yml`, `fuzz/Cargo.toml`, `crates/passcloud-desktop/tauri.conf.json`, `docs/threat-model.md`, `docs/v4-spec.md`, `package.json`, and `scripts/build-wasm.ts` establish the baseline in Current context. No CI run, review, proof, or artifact validation was performed in planning.
- **D0 / planning:** Whole-app verification considered → outstanding audit, CI fuzz, and distribution evidence are independent of an application proof → prioritize those gates and keep a narrow, optional-for-release pilot. Reassess only when the specific assurance question changes.
- Add check entries as `ID | local timestamp | task and environment/SHA | expectation vs observation | verdict/evidence | next action`. Store large sanitized outputs in approved artifact storage and link them. Add decisions as `old assumption → evidence → revised action; affected task IDs; superseded evidence; checks to rerun`. No secrets or recovery data in this file or artifacts.

## Time log

File: `.agents/plans/2026-12-29_233854-passcloud-release-assurance.plan.json`.

Header: project `""`, customerId `""`, caseTask `""` (no workspace time-tracking rule found), timezone `America/Los_Angeles`, branch `master` as planned. Leave `enteredInNetSuite` false. Do not enter time in an external system without a request.

Before the next task and before yielding, close every span:

1. If tracked product files changed, commit the verified slice on the plan branch in the owning repository, separate from this plan and JSON, when execution commits are authorized. Commit only the executing agent's slice, using the runtime's selective commit facility if available. Do not bypass hooks. Preserve the branch unless explicitly changed before the first product commit. For a broken or unauthorized-to-commit slice, do not commit just for a hash; keep it open and record why.
2. Append or extend an entry, then recompute `totals.session`. Same-minute work counts as one minute; split at midnight or a pause. `hours` is `minutes / 60` rounded to two decimals. Round only the session total to the nearest 15 minutes for `suggestedTimesheet` (7 down, 8 up). Extend only the current uninterrupted entry with the same date and task IDs.
3. Record `date`, `start`, `end`, `minutes`, `hours`, `caseTask`, `title`, `taskIds`, `actions`, and `commits`. Name the todo id in both `taskIds` and `actions`. Product commit objects are `{repo, hash, time, subject}`. Any no-product-commit span, including investigation or waiting-boundary work, has `"commits": []`. Run the plan format and time-log reviewers for any updates when available and correct all failures before relying on the checkpoint.
4. A todo is not `completed` until the entry is saved and any required product commits are listed. When execution commits are authorized, commit this plan and the JSON together on the same branch after logging; do not list the bookkeeping hash. Do not invent times/hashes or create a todo only to update this file. Keep the checkpoint current even if completed work has no product diff.
