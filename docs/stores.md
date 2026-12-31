# Store entries (Android BA-25, native app; iOS BA-23)

Android listing (BA-25/T08) lives in `code/android/fastlane/metadata/android/de-DE/` (title, short and full
description, `changelogs/`, `images/`), uploaded by fastlane `supply` when the workflow `Android` is dispatched
with `eintrag: true`. Icon 512×512, feature graphic 1024×500 and phone screenshots (dark screen tests, padded to
2:1) come from `code/build/android_eintragsbilder.sh`. Privacy policy URL:
`https://chat.marlonmagdich.de/datenschutz` (`/datenschutz.html` redirects).

## Play Console – app setup
- New private developer account (AU-15). Store title and home-screen name „mmd. chat“ like iOS (AU-14, admin: „Ja“
  to „Auch auf Android „mmd. chat““; texts inside the app too since BA-32, D-39), package `de.marlonmagdich.chat`,
  default language de-DE, app (not game), free.
- Countries: Germany, Austria, Switzerland only (admin, AU-11: „nimm mal bitte alle Länder außer Deutschland ,
  Schweiz und Österreich raus.“).
- Category: Kommunikation. Contact e-mail: the admin's developer e-mail. Website: https://chat.marlonmagdich.de
- Play App Signing on; upload key = access entry `android-upload-schluessel` (PKCS12 base64 in `keystore`, alias in
  `benutzer`, cert SHA-256 in field `sha256`). After the first upload, copy the **app signing** certificate SHA-256
  from Play Console → „App-Integrität“ into `assetlinks.json` before passkeys are switched on (`CHAT_PASSKEYS`).
  FE-15: the app signing SHA-256 also comes from the API (`play-api.sh GET /generatedApks/<versionCode>`, field
  `certificateSha256Hash`) and is in `crates/server/src/statisch.rs` (`ASSETLINKS`, so far only for invite links; passkeys
  additionally need the relation `delegate_permission/common.get_login_creds`).
- Invitation page `/einladung` (FE-15) names Android as a closed test and links the join page: change it at the public release.
- Account deletion (Play „Datensicherheit“ → „Kontolöschung“): in-app „Einstellungen → Konto löschen“; web link
  `https://chat.marlonmagdich.de/datenschutz#loeschen` (steps, deleted and retained data).
- Play Integrity: link the Google Cloud project under „App-Integrität“ (AU-18); the server checks the verdict
  (`play-integrity` entry), the app adds its own root checks as `warnung`.
- Ads: none. Target audience: 18+ (not designed for children). News app: no. Government app: no.
- App access („App-Zugriff“, review account): registration needs an invite. Google rejects single-use codes, so the
  reviewer gets the reusable invite `server einladung pruefer` (180 days, 25 registrations, D-36), stored as access
  entry `play-review-zugang` (field `code`). Enter it in Play Console as „Einladungscode“ with the steps „Konto
  erstellen → Einladungscode eingeben → Benutzername + Passphrase frei wählen“ (no fixed username/password exists:
  every review creates its own account). For a chat partner the reviewer adds the contact `pruefkontakt` by name
  (bot: `code/scripts/pruefkontakt.sh`, D-30), as for App Review. Renew before expiry: new entry `play-review-zugang-2`.

## Data safety (Datensicherheit)
| Question | Answer | Reason |
|---|---|---|
| Collects or shares user data? | Yes, collects; no sharing | account name, device keys, push token reach the server |
| Encrypted in transit? | Yes | Tor (onion service) or TLS; content additionally E2E (MLS) |
| Users can request deletion? | Yes | in-app „Konto löschen“ deletes all server data |
| Personal info → Name / user IDs | User IDs: collected, required, purpose „App-Funktionalität“, „Kontoverwaltung“ | username (pseudonym) |
| Messages, photos, files | Not collected | end-to-end encrypted, the operator cannot read them; Play's definition excludes data that only the user and recipients can access |
| Device or other IDs | Collected, optional, App-Funktionalität | FCM token, only with notifications on; device level from Play Integrity (passed/warning), required, „Betrugsprävention, Sicherheit und Compliance“ |
| App activity, location, contacts, financial, health, audio, web history, diagnostics | Not collected | no analytics, no crash reporting |
| Reports (Melden) | Messages → Other in-app messages: collected, optional, purpose „Betrugsprävention, Sicherheit und Compliance“ | user-chosen messages sealed to the operator |
| Data shared with third parties | No | Cloudflare and Google act as service providers (processing on our behalf, not „sharing“ per Play definition) |

## Content rating (IARC questionnaire)
- Category: „Kommunikation / soziale Netzwerke“ – app lets users communicate.
- Violence, sexuality, language, controlled substances, gambling: none in the app's own content → No.
- User interaction: users can interact / exchange content: **Yes**; shares location: No; digital purchases: No.
- User-generated content moderation: report („Melden“) and block („Kontakt blockieren“) in the app: Yes.
- Expected result: USK „ab 12“ / PEGI 12 class with „Nutzerinteraktion“ notice (typical for messengers).

## Release
- CI (`.github/workflows/android.yml`) builds every main push in the pinned image (`code/build/Dockerfile.android`),
  publishes the checksums (artifact; with upload secrets also a GitHub release `android-<version>-<code>`), signs the
  AAB with the upload key, releases it on the internal track (`completed`) and then promotes it to `alpha` (closed
  test). Automatic since AU-44 (22.12.2026): main is pushed only after a passed review. Production is never automatic.
  Manual dispatch: default `internal`/`draft`, no promotion. Dispatch inputs: `spur` internal | alpha (closed test) | production, `eintrag`.
- Secrets: `code/werkzeuge/github-secrets.sh` (entries `android-upload-schluessel`, `play-dienstkonto-datei` (full
  JSON; `google-play-dienstkonto` holds only the private key), `fcm-dienstkonto`, `play-integrity`).
- First upload of a new app is manual in Play Console (AU-29, 12.12.2026): versionCode 688 signed locally with the upload
  key, handed over as a draft GitHub release; later versions via the workflow. Testers: Google group (AU-19, AU-28),
  set on the track `alpha` (Play Console „Tester“ or API `edits.testers`).
- Play API from the Werkstatt: `code/werkzeuge/play-api.sh` (needs the „Google Play Android Developer API“ enabled in the
  Google Cloud project; the service account may not enable it itself). Tester codes: `server einladung tester` (single-use,
  60 days, D-38), access entry `play-tester-codes`.
- Two Google Cloud projects: Firebase `mmd-chat01` (851971621362, FCM) and Play `mmd-chat-1` (581775456254, Play API and the
  Play Integrity tokens the app requests, `play-integrity/projekt_nummer`). The Firebase account cannot decode Integrity
  tokens (403). The server needs a separate, role-less account of `mmd-chat-1`: entry `play-integrity-dienstkonto-datei`;
  never the Play release account. Without it every Android registration is refused, for testers and Google's reviewers
  alike. Submit the release only after that.
- The API refuses `edits.testers` on commit (403 „upgraded to use open or closed testing“) until „Google Groups“ is selected
  once in the Play Console; done for `alpha` (AU-33), `internal` has its own tester list there.
- Order before the closed test: device trial over the internal track (registration = real Play Integrity verdict), then
  submit the `alpha` release, then share the join link and one code per tester. A push to main also promotes to
  `alpha`; by hand: `play-api.sh PUT /edits/<id>/tracks/alpha` (same versionCode, no second upload).
- Store listing saved with AU-37 approval (16.12.2026, AU-38). `code/werkzeuge/play-eintrag.sh` uploads texts and images
  without a new build; the default is a dry run (validated by Google, discarded). `--speichern` commits, and Google then
  sends the changes for review automatically, so run it only together with the submission of the closed test.
  There is no „save without review“: Google refuses `changesNotSentForReview` for this app (400, tried 16.12.2026).
- Draft app (never published outside internal testing): on `alpha` the API accepts only `draft` („Only releases with status
  draft may be created on draft app“), so submitting the closed test is a click in the Play Console. On `internal` a
  release with `completed` validated. On 16.12.2026 the API returned `completed` for 814 on both `internal` and `alpha`.
  Check review approval and continuous opt-ins separately in the Console (AU-38).
- Personal developer accounts created after 2023-11-13 need a closed test (track „alpha“) with ≥ 12 testers who stay
  opted in for 14 days before production access (T09; tester list: admin decision).
- Production after admin acceptance: dispatch with `spur: production`, or promote in Play Console. Rollback: halt
  the rollout in Play Console.

# App Store (iOS, BA-23)

Bundle id `de.marlonmagdich.chat`, store name „mmd. chat“ (AU-04; home-screen name the same, AU-05), primary language de-DE, category Soziale Netze
(secondary: Dienstprogramme), free, iPhone only, iOS 17+. Privacy policy URL as above.

## App Privacy (App Store Connect „App-Datenschutz“)
Must match `code/ios/App/PrivacyInfo.xcprivacy`. Tracking: **No** (no ATT prompt, no tracking domains).

| Data type | Collected? | Linked to user | Tracking | Purpose | Reason |
|---|---|---|---|---|---|
| Identifiers → User ID | Yes | Yes | No | App Functionality | username (pseudonym) |
| Identifiers → Device ID | Yes | Yes | No | App Functionality | APNs device token, only with notifications on |
| User Content → Other User Content | Yes | Yes | No | App Functionality | messages the user chooses to report („Melden“), sealed to the operator |
| User Content → Emails or Text Messages, Photos or Videos, Audio, Other files | No | – | – | – | end-to-end encrypted; Apple excludes data the developer cannot read („data that is end-to-end encrypted … not collected“) |
| Contact Info, Health, Financial, Location, Contacts, Browsing/Search History, Purchases | No | – | – | – | not processed |
| Usage Data, Diagnostics (crash data, performance) | No | – | – | – | no analytics, no crash reporting; Apple's own opt-in crash reports are not ours |
| Sensitive Info | No | – | – | – | – |

Required-reason APIs declared in the manifest: UserDefaults `CA92.1` (device-only settings),
SystemBootTime `35F9.1` (Rust runtime/Tor elapsed time), FileTimestamp `C617.1` (store inside the container).
No third-party SDKs with own manifests (Rust code is linked statically as `klientFFI.xcframework`).

## Push (APNs)
- Entitlement `aps-environment: production` for every configuration: only TestFlight/App Store builds reach
  devices (CI builds Debug for the simulator only), so a development entitlement is not needed. The app registers its token with `PUT /api/push {art: "apns"}`
  after unlock (and again when iOS hands over a new token).
- The server needs the APNs auth key: shared access entry `gemeinsam/apns-schluessel` (fields `p8` on one line,
  `schluessel_id`, `team`; team-scoped key) → `scripts/setup-env.sh` renders `CHAT_APNS_*`, topic = bundle id
  `de.marlonmagdich.chat`; the server strips the PEM markers itself. Without it, iOS devices get no pushes.
- Payload is always `{"aps":{"alert":"Neue Nachricht","sound":"default"}}` (D-22) – no sender, chat or content,
  so the lock screen never shows a chat name.

## App Store Connect – app setup (T06, D-29)
- New app: platform iOS, name „Sicherer Chat“, primary language Deutsch, bundle id `de.marlonmagdich.chat`,
  SKU `sicherer-chat-ios`, full access. Bundle id capabilities: App Attest, Associated Domains, Push Notifications.
- Created by the admin on 10.12.2026 (AU-04) as **„mmd. chat“**, Apple id `6845412558`; `fastlane/metadata/de-DE/name.txt` matches. Home-screen name (`CFBundleDisplayName`) also „mmd. chat“ (AU-05 „Ja“); in-app texts too since BA-32 (D-39).
- Pricing: free, base territory DEU (price schedule set via API 11.12.2026). Availability: **Germany, Austria, Switzerland only**, no automatic new territories (D-32; set via `asc-api.sh POST /v2/appAvailabilities` with all 175 territories, `available` true for DEU/AUT/CHE).
- Submission (BA-27/T11): version 1.0, build 21, submitted for App Review 11.12.2026 13:54 UTC via `PATCH /v1/reviewSubmissions/26bca897-… submitted=true` → `WAITING_FOR_REVIEW`. Export compliance unchanged (key NO, D-31; availability checked: DEU/AUT/CHE, no France).
- Age rating: no objectionable content; „Unrestricted Web Access“ No; user-generated content / messaging: Yes
  (report and block in the app) → expected 12+ (17+ only if Apple insists for unmoderated chat; accept it). Set via API 11.12.2026
  (`ageRatingDeclarations`: all content NONE/false, `messagingAndChat` and `userGeneratedContent` true); content rights
  `DOES_NOT_USE_THIRD_PARTY_CONTENT`, secondary category UTILITIES. App Privacy and DSA trader exist only in the web UI (AU-22).
- Content rights: no third-party content. Copyright: „2026 Marlon Magdich“.
- Support URL: https://chat.marlonmagdich.de/impressum.html · Marketing URL: https://chat.marlonmagdich.de ·
  Privacy policy URL: https://chat.marlonmagdich.de/datenschutz.html
- **DSA (EU Digital Services Act): Trader** – name, address, phone and e-mail exactly as in
  `code/web/impressum.html` (phone and e-mail must be verified in App Store Connect once).

### Export compliance (Info.plist `ITSAppUsesNonExemptEncryption` = NO, D-31)
| Question in App Store Connect | Answer |
|---|---|
| Does your app use encryption? | Yes |
| Proprietary or non-standard algorithms? | No – MLS (RFC 9420), X25519, ML-KEM-768 (FIPS 203), ML-DSA-65 (FIPS 204), Ed25519, AES-GCM, ChaCha20-Poly1305, SQLCipher, TLS, Tor |
| Standard algorithms instead of / in addition to Apple's OS encryption? | Yes |
| Available in France? | No (France excluded, D-29) |
US EAR: mass-market encryption software (5D992.c, License Exception ENC §740.17(b)(1)); no CCATS needed.
Apple may still ask for documentation on the first upload; answer it with this table.
Apple has no documentation path for this case: the API refuses an `appEncryptionDeclaration` unless proprietary crypto or availability in France (409, 10.12.2026), so there is no `ITSEncryptionExportComplianceCode`; YES without a code fails upload validation (ITMS-90592), and the build field `usesNonExemptEncryption` = true does not stick without a declaration. Apple defines NO as encryption „exempt from export compliance documentation requirements“, which is this case, so the key is NO (build 7 was set to `false` via the API). The year-end self-classification report to BIS (EAR 740.17(b)(1)) stays due.

## App Review (T07)
Guideline checks: account deletion in the app (Einstellungen → Konto → „Konto löschen“, 5.1.1(v)); user-generated
content (1.2): „Melden“ in every chat (up to 20 messages, reason, comment), „Kontakt blockieren“, support e-mail
in Einstellungen → „Hilfe und Kontakt“; privacy policy linked in the app and on the welcome screen.

**Sign-in information** (App Store Connect → App Review → „Anmeldung erforderlich“): no username/password exists –
accounts are created in the app with an invite code. Enter the code from access entry `app-review-zugang`
(field `code`, valid 7 days, single use) in the notes. **Before every submission** create a fresh one if expired:
on the LXC `docker compose exec -T server /app/server einladung`, revoke the old one (`… einladung zurueckziehen <code>`).
`werkstatt-zugang` never overwrites, so store it under a new numbered name (`app-review-zugang-2`, 11.12.2026; `-3` for the TestFlight beta review; next `-4`)
and PATCH it into the review notes with `asc-api.sh PATCH /v1/appStoreReviewDetails/<id>` (code piped, never printed).

**Review notes** (paste, German UI, English notes):
> mmd. chat is an end-to-end encrypted messenger (MLS, post-quantum hybrid key exchange). Registration is
> invite-only; please use this invite code: <code>.
> Steps: „Konto erstellen“ → allow or skip notifications → enter the invite code → choose any username → the app
> shows a 12-word passphrase; save it (e.g. screenshot is fine for review) and answer the recall question.
> To try messaging, add the test contact: Kontakte → „Per Benutzername“ → pruefkontakt.
> It answers every text with „Antwort: <your text>“.
> Report/block: Kontakte → tap the contact → „Melden“ / „Kontakt blockieren“ (groups: group info → „Melden“). Delete account: Einstellungen → „Konto löschen“.
> The app requires App Attest (real device); it does not run in the simulator against our server.
> Connections always go through Tor (no switch); the first connection can take up to a minute and the app shows the progress. If Tor cannot connect, the app shows „Verbindungsprobleme“ with help and „Erneut versuchen“.

Contact information for App Review: name, phone and e-mail as in the imprint.

**Terms / EULA** (T12): Apple standard EULA plus own terms of use https://chat.marlonmagdich.de/nutzungsbedingungen (zero tolerance, report/block, 24 h review, account removal); the app shows the consent note before „Prüfen und Konto erstellen“.

**Test contact `pruefkontakt`** (D-30): before submitting run `bash code/scripts/pruefkontakt.sh start` (first start
mints the attestation-free invite `server einladung pruefkontakt` and registers the account; passphrase in access
entry `pruefkontakt`); check with `… status`; after the review decision `… stopp`. Contacts see it as
„Gerät mit Warnung“. It accepts every request and answers every message; it never logs content.

## Release pipeline (T08, D-21)
- Shared vault entries (admin, 09.12.2026): `gemeinsam/apple-team` (field `team_id`), `gemeinsam/app-store-connect`
  (App Store Connect team key; fields `key_id`, `issuer_id`, `p8` stored on one line). Key role is Admin (AU-03);
  App Manager would suffice. `bash code/werkzeuge/github-secrets.sh` rebuilds the PEM and copies them into
  GitHub secrets `APPLE_TEAM_ID`, `ASC_KEY_ID`, `ASC_ISSUER_ID`, `ASC_KEY_P8`.
- Signing is **manual** (automatic/cloud signing fails: the team has no registered devices, so Xcode cannot create
  the development profile it archives with). `bash code/werkzeuge/ios-verteilung.sh` created (10.12.2026) the
  Apple Distribution certificate `34P3VN693C` (valid until 09.12.2027) with a fresh key and the App Store profile
  „Sicherer Chat App Store“ via the API (`code/werkzeuge/asc-api.sh`, ES256 JWT with openssl); vault entries
  `ios-verteilung` (p12 password) and `ios-verteilung-p12` (base64 p12) → GitHub secrets `IOS_P12_PASSWORT`,
  `IOS_P12_B64`. CI imports the p12 into a temporary keychain and fetches the profile by name. Renewal before
  expiry: revoke the certificate, delete both entries and the profile, rerun the script, then `github-secrets.sh`.
  The team now has three distribution certificates (two belong to other apps).
- An App Store Connect app record cannot be created with the API key; it was created by hand (AU-04).
- `.github/workflows/ios.yml` (macos-15): the only Apple entry point (D-42, BA-36). Order: job `freigabe` (Linux) → iOS tests → TestFlight.
  - Starts by itself on main when `Android` or `Android-Tests` finishes and on pushes with iOS files, always for the tip
    of main. `freigabe` lets it through only if the newest run of each is green, counting runs of the commit and of those
    whose differences that workflow does not build (iOS files, checks of the Apple start, project notes); any other file,
    also under `code/tests/` or `code/werkzeuge/`, needs a new Android run. Android still running: nothing starts, the check repeats when it finishes. Red or missing: run is red.
  - Once per state: the commit status `apple` (`apple-tests` for tests alone) marks the start; no second start until an
    iOS input changes. Repeat a failed or unassigned macOS job with `gh run rerun <id> --failed`, not with a new start.
  - By hand (`gh workflow run ios.yml --ref main -f …`), same check: `nur_tests=true` stops after the tests (always so
    on other branches, where green Android-Tests are enough); `eintrag=true` skips only the once-per-state check;
    `uebergehen="<reason, at least 10 characters>"` skips the whole check; `trocken=true` only shows the decision.
    Without GitHub: `python3 code/werkzeuge/apple_freigabe.py --commit <sha> --trocken`.
  - TestFlight job: builds a signed archive and uploads it to
  TestFlight (`fastlane testflight_hochladen`, build number = workflow run number). Manual dispatch with
  `eintrag: true` also uploads `code/ios/fastlane/metadata` + screenshots (`fastlane eintrag_hochladen`), never submits.
- Listing (T09): texts in `code/ios/fastlane/metadata/de-DE/`; screenshots (6.9″, 1320×2868) are committed in
  `code/ios/fastlane/screenshots/de-DE/`: chat list, chat with demo partner „lena“, one-time message, in-person QR,
  welcome. They come from `testEintragsbilder` in the iOS-Tests workflow (`build/ios_eintragsbilder.sh` picks them,
  artifact `ios-ui-tests`); after UI changes copy the new set from the artifact and commit it.
- Submission for review stays manual in App Store Connect after the admin accepted the TestFlight build.
- External TestFlight testing (BA-27, 11.12.2026): group „Tester“ (external) holds the build; Beta App Review details
  (contact, notes with the reusable invite code `play-review-zugang` since 16.12.2026), beta description and „Was testen“ (de-DE) are set via
  `asc-api.sh`. Add a tester: `POST /v1/betaTesters` with the group relationship; the invite mail goes out once the
  build passes Beta App Review. A new build: `POST /v1/betaGroups/<id>/relationships/builds`, then
  `POST /v1/betaAppReviewSubmissions` for it. Testers still need an app invite code to register.
  16.12.2026: build 30 (1.0.1) added to the group and submitted for beta review (admin request); testers see it once Apple approves.
  Build 31 (1.0.1, BA-32, first one with „mmd. chat“ inside the app) is in internal testing only; group „Tester“ still has build 30.
- Open for the next App Store version (BA-32): live 1.0 still has the old description („Sicherer Chat ist …“). Dispatch `ios.yml`
  with `eintrag: true` for the new text and PATCH the review notes above (they no longer mention an in-app name).
