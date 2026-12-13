# Security policy

LabDesk keeps medical data, so security reports are taken seriously.

## Supported versions

Only the latest release is supported. Update from Settings > About, or download the newest installer.

## Report a vulnerability privately

Please **do not open a public issue** for a security problem. Write to **syedmutaibnazir@gmail.com** with:

- what you found and where,
- the steps to repeat it (use made-up data only),
- the LabDesk version.

You can expect a first reply within 7 days. We will tell you when it is fixed and, if you wish, thank you in the changelog.

## What is in scope

- Bypassing sign-in, roles or the lock after wrong passwords.
- Changing an approved or delivered report without leaving a record.
- Reading or changing data from another program or a web page through the local bridge (127.0.0.1, ports 47653 to 47662).
- Weak handling of backup passwords or the email password.
- Forged reports that still pass the QR verification.

## Good to know

- LabDesk stores everything in one local file, **encrypted with AES-256 (SQLCipher)**. The key is made on the computer and wrapped by Windows (DPAPI), so only that Windows user on that computer can open the file. Copying `lab.db` to another computer or a USB stick gives nothing readable. Someone who is signed in to that Windows account can still run LabDesk, which has its own sign-in. Use a Windows password and BitLocker (full-disk encryption).
- **Every backup is encrypted** with the backup password (ChaCha20-Poly1305, PBKDF2-SHA256 with 600,000 rounds). Nobody can open one without the password, not even the developer. That is by design.
- Report PDFs that a person saves or prints are normal files in Documents\LabDesk\Reports. They are meant to be handed out, so they are not encrypted.
- Data files from before encryption are converted on the first start of the new version and the open copy is overwritten with zeros and deleted (on an SSD this is best effort; BitLocker covers deleted data).

## Please do not

- Test against a real lab's data.
- Share a vulnerability publicly before it is fixed.
