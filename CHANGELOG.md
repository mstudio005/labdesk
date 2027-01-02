# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/) (while the number starts with 0, any release may change things).

## [Unreleased]

### Added
- **Report screen is tidier:** the buttons are SAVE, PHOTO / AI, APPROVE, HOLD, REJECT, CORRECT, MARK DELIVERED, EMAIL, WHATSAPP, PRINT REPORT and PRINT PDF. Everything else (letterhead, bill header and paper, PRINT BILL, BILL PDF, RECEIVE PAYMENT, QUICK VIEW) is behind a new **QUICK SETTINGS** button.
- **Print layout:** tests flow on (as before), a new page for each department, or a new page for each test. The lab's default is in Settings > Report paper; QUICK SETTINGS changes it for the report on screen only.
- **Patient details and QR code on every page of a report**, so a second test (or any later page) carries them too. On by default; turn off in Settings > Report paper.
- **Calculated values can be typed by hand, one line at a time:** each calculated line has an EDIT button (and AUTO to go back to the formula). Only that line of that report changes.
- **Test names are centred** above their tables by default; Settings > Report paper can put them back at the left.
- **Admin setting: no password when deleting a report** (the reason is still asked).
- **Choice colours in dropdown results:** besides `{H}` (yellow), type `{R}` (or `{H-R}`) after a choice to print it red like a critical value, or `{B}` to print it bold only (not counted as abnormal).
- **Patient address on the report:** printed in the patient block (up to 2 lines). Turn it off in Settings > Report paper ("Print the patient's address").
- **Analyzer quick patient form has a Title:** the list shows only titles that fit the gender the analyzer reported (Male: Mr, Master, Dr, Baby; Female: Mrs, Miss, Dr, Baby; Other: Dr, Baby), and the gender is locked to the analyzer's value. To change it, create the report and correct the patient afterwards.
- **Titles on New Patient:** Auto, Mr, Mrs, Miss, Master, Dr and Baby. Choosing Mr or Master sets the gender to Male, Mrs or Miss to Female, and the gender stays fixed until the title is set back to Auto. The title can be corrected later with the patient's details.
- **The size of the printed results is a free percentage** (70 to 200) in Settings > Report paper, instead of four fixed steps.
- **Check a printed report with a phone** (Scan page, USE A PHONE). LabDesk shows a code; the phone opens a page from LabDesk on the lab Wi-Fi, takes a photo of the printed report (or picks a picture of it), and LabDesk reads the QR code from the photo and shows the patient, the report and whether the paper is genuine. The USB scanner still works (marked legacy).
- **AI on New Patient reads the tests and the results too.** One photo fills the patient's details, chooses the tests that are written on the paper and keeps the values it read; they are saved as a draft when you press Register (nobody has approved them). To read results later, use PHOTO / AI inside the result sheet as before.
- **Size of interpretations, any size you like:** type a percentage (60 to 180, 100 = normal) for the whole lab in Settings > Report paper, and optionally a different percentage for each test in the test editor.

### Changed
- **A blood count made straight from the analyzer is marked paid** (cash, in full) whether printed at once or edited first.
- **Calculated lines show the method CALCULATED** by default.
- **Long patient names are never cut short.** The report's patient block wraps the name (and the referred-by line) and grows to fit; the patient heading on screen wraps too.
- **"Paid now" starts as the full bill** and follows the total until you type your own amount.
- **The backup password is hidden** in Settings > Data & backup. SHOW asks for your password, and for the authenticator code if you use one.
- Interpretations that came with the test list (tables and lists written as web text) now print as real tables, bullets and headings inside the box. The box keeps a little more room above the bottom margin, so it does not touch a signature printed on the letterhead.

### Fixed
- **Report paper settings no longer overflow** their box.
- **The signature, the name and the end-of-report line follow the last result directly.** If they do not fit under it, only they are made more compact (smaller signature, name on one line); the text of the report is never shrunk, and the size of the interpretation no longer changes the size of the results.
- **Titles:** only Mr, Mrs, Miss, Master, Dr, Baby and Auto are offered, always the same list. Choosing Mr or Master sets Male; Mrs or Miss sets Female.
- **The method of a test is printed** in small grey letters under its name (for example under Bilirubin Total), when the test has a method. Blood counts (CBC, analyzer graphs) leave it out by default. It can be switched off for the whole lab (Settings > Report paper) and each test can choose Lab setting, Always or Never.
- **High and low results were not coloured** for tests whose normal range was only typed as text, such as "Up to 40" or "Male: 13 - 17". LabDesk now reads the limits from that text. Reports saved earlier are coloured too when printed again.

### Changed
- **Interpretations print in a neat box** with bullets, headings and tables. Type `- ` for a bullet, `# ` for a heading, and put `|` between columns to make a table. Long text no longer runs off the page.
- **High results print red bold and low results blue bold.** Settings > Report paper can switch back to plain black bold.
- **One switch for all interpretations:** the big button at the top of Settings > Tests prints the interpretation of every test that has one. Each test can opt out (Interpretation on report: Never) or always print (Always).
- The "Approved by: name" line at the end of a report is now off by default. Settings > Report paper can turn it on.

### Security
- **The lab data file is now encrypted on disk** (AES-256 with SQLCipher). The key is made on the computer and protected by Windows for the signed-in user, so a copy of `lab.db` taken to another computer, a USB stick or a cloud folder cannot be read. An older, open data file is converted on the first start; the open copy and its journal files are overwritten and deleted. If the conversion cannot be checked, nothing is changed.
- **Every backup is now encrypted.** There is no "Not locked" choice any more. A lab with no backup password gets a strong one made by LabDesk, shown once to an Admin to write down; an Admin can read or change it in Settings > Data & backup. Backups from older versions that were not locked are locked the next time a backup is made. Backup keys now use 600,000 PBKDF2 rounds (older backups still open).
- Backups and restores are done in memory: an open copy of the data is never written to the disk. Deleted data is overwritten inside the database file (`secure_delete`).
- Leftover files that could hold patient data (AI request files, test previews, old restore copies) are removed when LabDesk starts.
- **Important:** the data now opens only on the computer and Windows user that made it. To move to a new computer, restore a backup (you need the backup password).

### Fixed
- A report with more than one test no longer cuts a test in half at the page end. A test that does not fit in the space left starts on the next page.
- New Patient: chosen tests move to the top of the list, every chosen test is listed with its price in the bill, and the total adds them all up. A test with no price set shows "no price" in amber.

### Changed
- The choices box in the test editor wraps long lists instead of running off the side.


### Added
- Dropdown choices can be highlighted in yellow on the report: type {H} after a choice, for example `NOT SEEN, +, ++ {H}, +++ {H}`.
- New Patient screen redesigned: patient, tests and bill side by side so everything is visible, department chips, a SELECTED badge, and CLEAR FORM.
- **A main button on New Patient** that saves the patient and then does what the lab chose in Settings > Lab details: show the bill in a window with ENTER RESULTS under it (default), print the bill at once, go straight to results, or only save. JUST SAVE is always there.
- Nicer tick in check boxes; the notification no longer shows square corners.
- **Hold and Reject** on a report. The doctor can put a report on hold (for example, waiting for a repeat sample) or reject it (for example, a spoiled sample) with a short reason. Such a report shows ON HOLD or REJECTED in the lists and cannot be approved until it is released.
- **Authenticator app sign-in** (optional). In Settings > My account a person can turn on a second step: a 6-digit code from an app such as Google Authenticator or Microsoft Authenticator. It works without internet. Eight backup codes are made, and an Admin can reset it for someone who lost their phone.
- **Write interpretation with AI** (BETA, off by default). In the test's interpretation box, WRITE WITH AI suggests a general text from the test name only. No patient and no result is sent.
- **Open the full documentation** on the website from Help.
- The bottom corner says LABDESK BETA while beta versions are on.

### Changed
- The beta switch moved to Settings > About & Updates (renamed), with a clear warning that beta versions can crash or damage data.
- In Settings > Tests, STANDARD LIST is now DEFAULT TESTS (red, asks for your password) and FETCH TESTS (marked as coming soon).
- Whole program: cleaner header, buttons and labels, and a glassy notification below the header.
- The data file is upgraded to version 6. Make a backup first: after this, an older LabDesk cannot open the data.

## [1.1.0-beta.2] - Test version: new Home screen

This is a beta (test) version. Only the Home screen and the look of the program changed. If you do not like the new look, tell us.

### Changed
- **New Home screen (BETA)**. A new look for Home, with a search box, an Import Analyzer button, count cards that link to their page, "Needs attention" with tabs (All, Waiting for results, Ready to hand over) and a button for the next step on every row, quick actions, the analyzer count, the "get your lab ready" steps with a progress bar, a short feature showcase and a footer with the backup status. Money due is shown only to people who handle money.
- **Customise Home**. Press CUSTOMISE on Home to hide any part, show it again, or press RESET TO DEFAULT. Each person keeps their own Home.
- **New colours and fonts**. The whole program now uses a warmer paper background with ochre and teal accents, and the Outfit, Commissioner and Source Code Pro fonts are built in, so it looks the same on every computer. The installer is a little larger because of the fonts.
- "Test backups for damage" is shown on Home as COMING SOON; it does not work yet.

## [1.1.0-beta.1] - Test version: Quick view, photos and AI

This is a beta (test) version. New features that are still being tested are marked BETA and are switched off until you turn them on.

### Added
- **Quick view** for results. In Settings > Tests, tick "Quick" on the lines you use most (for example in Urine Routine). On the result sheet, the QUICK VIEW button then shows only those lines, so they can be filled faster. SHOW ALL LINES brings back the rest.
- **Photo from a phone**. On a result sheet press PHOTO / AI, scan the QR code with a phone on the lab Wi-Fi, and send a photo of a machine slip or handwritten sheet. The photo can be kept with the report and looked at while typing the values.
- **Read results from a photo with AI (BETA, off by default)**. An Admin turns it on in Settings > Photo & AI. The AI only fills a draft: every value is shown next to the photo for a person to check or change, and the doctor still approves the report. Choose your own local or self-hosted model (private), or Claude, Gemini or OpenAI (marked PRIVACY RISK, because the photo goes to that company).
- **Privacy mode** for AI: cover the name and other personal details on the photo with black boxes before anything is sent. Full photo mode sends everything and is more accurate.
- **Fill the patient's details from a photo** on the New patient screen (separate switch, off by default).
- **What's new** screen after an update, and a "Get test versions (beta)" switch in Settings > About & Updates.
- Terms of Use and Privacy version 2: explains the photo and AI features. You are asked to agree again once.

### Changed
- Photos kept with a report are included in backups.

## [1.0.1] - Fixes

### Fixed
- LabDesk now opens maximized on every start and can be moved. The window can be smaller, so no button is ever off the screen.
- The Terms screen and the sign-in screen now have minimize, maximize and close buttons, and the window can be dragged by their top edge.
- Deleting a report also removes its entry from the Analyzer list (restoring the report brings it back). A loose Analyzer result now has a DELETE button.

### Added
- Tests have a "Print interpretation on report" switch. When it is on, the interpretation of the test is printed under its results.

## [1.0.0] - First release

The first public version of LabDesk.

### Added
- **Terms of Use and Privacy** (`TERMS.txt`): shown and accepted in the installer and the first time the program starts, and again whenever the text changes.
- Analytics page (Admin and Front desk): visits, money, busy hours, payment methods, departments, tests and referring doctors, with date ranges and comparison with yesterday.
- Email sending (Settings > Email, off by default) with Proton Mail, Gmail, Outlook and custom SMTP presets.
- LabDesk Bridge browser extension and the local listener it talks to (127.0.0.1, one-time code per report), so the WhatsApp button can attach the PDF for you.
- Bills: the lab's name, address or letterhead is no longer printed on a bill unless you switch **BILL HEADER** on (off by default, remembered). **BILL** chooses normal A4 paper or a thermal roll (80 mm or 58 mm), also remembered.
- Open-source release files: licence, contributing guide, security policy, issue and pull request templates, third-party notices.

### Changed
- The analyzer range choice is now named "Same as the analyzer" and stored as `analyzer`. Older databases that stored another value keep working and use the analyzer's own ranges.
- Source files carry SPDX licence headers.

## [0.1.7]

### Added
- Analytics core (queries and totals) with tests.

## [0.1.0] to [0.1.6] (private development releases)

### Added
- Patients, returning patients, bills, payments, discounts and balances.
- Result entry with normal ranges by age and gender, calculated lines, HIGH / LOW / CRIT marks.
- Approval, correction with a reason, delivery lock, reversible deletes.
- Reports with letterhead, eight patient-box designs, QR code and Ref code; QR scan verification.
- Roles, sign-in lock after wrong passwords, recovery code, audit log.
- Daily backups, cloud-folder copy, password-locked backups, restore.
- Blood cell counter link (HL7) with graphs.
- Automatic updates with a checksum check, crash report with one-click problem file.
- Summary and CSV export.
