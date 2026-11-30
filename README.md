# 🤿 Diving Club Manager

**A modern, open-source management platform for scuba diving clubs.**

Diving Club Manager helps scuba diving clubs keep their members, equipment and equipment loans organised in one place. Built with **Rust**, **Axum** and **PostgreSQL**, it aims to provide a simple, reliable and maintainable solution for everyday club operations.

[![CI](https://github.com/OWNER/REPOSITORY/actions/workflows/ci.yml/badge.svg)](https://github.com/OWNER/REPOSITORY/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/Rust-powered-orange?logo=rust)
![PostgreSQL](https://img.shields.io/badge/Database-PostgreSQL-blue?logo=postgresql)
![Docker](https://img.shields.io/badge/Deployment-Docker-2496ED?logo=docker)
![License](https://img.shields.io/badge/License-TBD-lightgrey)

---

## 🌊 Why Diving Club Manager?

Running a diving club involves more than organising dives. Members have qualifications, equipment needs regular maintenance, and borrowed gear needs to be tracked.

Diving Club Manager brings these activities together in a single application, helping clubs spend less time managing spreadsheets and more time enjoying the underwater world.

## ✨ Features

### 👥 Member management
- Keep track of members by their real names.
- Store diving qualifications without collecting email addresses or phone numbers.
- Record diving and apnea qualifications and certification levels.
- Support qualification levels:
  - N1, PN1, N2, PN2
  - N3, PN3, N4, PN4
  - E1, E2, E3, E4
- Import `.xlsx`, `.xls`, `.xlsb` or `.ods` member spreadsheets with the headers `Nom adhérent`, `Prénom adhérent`, `Niveau FFESSM Plongée` and `Niveau FFESSM d'apnée`. The extra-qualifications column is ignored. Duplicate names are kept as one member, existing qualification values are preserved, and only recognized diving/apnea levels are imported.
- Store apnea levels: Débutant, Apnéiste (Indoor Freediver 1*), Apnéiste en eau libre (Outdoor Freediver 1*), Apnéiste confirmé (Indoor Freediver 2*), MEF1, MEF2, and IE2.

### 🧰 Equipment management
- Organise equipment into categories.
- Record individual equipment items.
- Store equipment brands.
- Record regulator connection types:
  - DIN
  - Étrier
- Store sizes for BCDs and wetsuits.
- Track equipment availability and physical condition:
  - In stock, borrowed, or explicitly in revision
  - Ready or needs repair
- Configure per-category characteristics for cylinders, regulators and BCDs/stabs.
- Select a club member as the owner of a member-owned cylinder.
- Record dated TIV inspections and their post-inspection status.
- Assign maintenance-responsible members and flag TIV-qualified members.
- Mark members as part of the material team.
- Inspect full item details and review its TIV and equipment event history.
- A NOK TIV marks equipment as needing repair; À réviser and À requalifier keep it out of stock until revision is completed.
- Start and complete revisions through dedicated actions with required event comments; completion appends a TIV status-change entry and returns the item to stock without overwriting the original TIV finding.
- Record physical-condition changes and revision transitions with explanations in equipment event history.
- Organise equipment entry into basic details, category characteristics, identification and maintenance, and notes.
- Show database error details in the interface to make failed operations easier to diagnose.
- View per-category totals, stock, loans/revisions, repairs, and inspections awaiting review.
- Filter inventory by category and size and sort it in either direction.

### 📦 Equipment loans
- Find members with case-insensitive name autocomplete.
- Review a multi-item checkout before confirming it.
- Filter available checkout items by category while keeping selections across categories.
- Check equipment out to club members.
- Include multiple items in a single loan.
- Record checkout and expected return dates; due dates are date-only.
- Track whether equipment is available or currently borrowed.
- Keep a history of equipment movements and comments.

### 📊 Excel export
- Export equipment information to Excel.
- Include member apnea levels in the backup workbook.
- Make inventory information easier to review and share.

### ⚙️ Continuous Integration
- GitHub Actions workflow.
- Automated Rust checks and tests.
- Clippy linting.
- Docker image build verification.

---

## 🛠️ Technology stack

| Technology | Purpose |
|---|---|
| Rust | Backend application |
| Axum | Web framework |
| SQLx | Database access |
| PostgreSQL | Relational database |
| HTML / CSS / JavaScript | User interface |
| Docker | Containerisation |
| GitHub Actions | Continuous integration |

---

## 🔐 Privacy and deployment security

The application retains members' names and internal UUIDs because they are needed for club operations. It does **not** collect or store member email addresses or phone numbers in this version. Home addresses and dates of birth are not part of the member form.

The Excel export includes member names but excludes email addresses, phone numbers, loan free-text notes and equipment-history comments. Free-text comments entered in the application can still contain personal information, so do not put contact details, medical information or other sensitive data in comments.

**Public deployment warning:** this version does not provide authentication or role-based access. Do not expose it directly to the public internet. Add authentication and authorization, put the app behind an HTTPS reverse proxy, and restrict access before sharing a public URL. PostgreSQL should remain on the private Docker network and must not have a public port.

Deployment safeguards:
- Copy `.env.example` to `.env` and set a unique, long `POSTGRES_PASSWORD`.
- Never commit `.env`, database dumps or exported workbooks.
- The app port is bound to `127.0.0.1:8080` for access through a host reverse proxy.
- Keep database backups private and remove old backups and exports securely when no longer needed.
- Use `RUST_LOG=warn` in production and avoid logging request bodies or personal data.

### Database initialization

The database schema is defined in `migrations/0001_initial.sql` and is intended for a **brand-new PostgreSQL database**. Recreate the database from scratch when testing schema changes; this project does not yet maintain upgrade migrations for an existing database.

TIV inspections and later status changes are stored as dated entries in `equipment_tiv_inspections`; `entry_type` distinguishes inspection results from subsequent status changes. Regulator, cylinder and stab measurements are stored in their own one-to-one detail tables, while `latest_equipment_tiv` provides the current status for inventory and availability checks.

## 🚀 Getting started

### Prerequisites

Before running the project, make sure you have:

- [Docker Desktop](https://www.docker.com/products/docker-desktop/)
- [Git](https://git-scm.com/)

### 1. Clone the repository

```bash
git clone https://github.com/OWNER/REPOSITORY.git
cd REPOSITORY
```

### 2. Configure environment variables

Check the project's Docker Compose configuration and `.env` requirements.

Copy `.env.example` to `.env` and replace the placeholder with a long, unique password. Keep `.env` private.

**Never commit passwords, database credentials or other secrets to GitHub.**

### 3. Start the application

```bash
docker compose up --build -d
```

### 4. Open the application

Visit:

**http://localhost:8080**

To follow application logs:

```bash
docker compose logs -f app
```

To stop the application:

```bash
docker compose down
```

---

## 🗂️ Project structure

```text
.
├── .github/
│   └── workflows/
│       └── ci.yml
├── migrations/
├── src/
├── Cargo.toml
├── Cargo.lock
├── Dockerfile
├── docker-compose.yml
└── README.md
```

*The exact structure may vary as the project evolves.*

---

## 🧪 Development

If you have Rust installed locally, you can run the following checks:

```bash
cargo check
cargo test
cargo clippy --all-targets --all-features
```

The GitHub Actions workflow runs automated checks when changes are pushed or pull requests are opened against the configured main branches.

---

## 🗺️ Roadmap

Planned improvements for future versions:

- [ ] Excel import for equipment inventory.
- [ ] More detailed equipment maintenance tracking.
- [ ] Improved member and equipment search.
- [ ] Equipment history and reporting improvements.
- [ ] Authentication and user roles.
- [ ] QR code support for faster equipment identification.

---

## 🤝 Contributing

Contributions, ideas and bug reports are welcome!

1. Fork the repository.
2. Create a feature branch.
3. Make your changes.
4. Run the relevant tests.
5. Open a pull request with a clear description.

If you find a bug or have an idea for an improvement, feel free to open an issue.

---

## 📜 License

Add the project's chosen open-source license here before publishing or redistributing the software.

---

## 🐠 Built for diving clubs

Made with ❤️ and Rust, for the people who make diving clubs work.

**Less paperwork. Better equipment tracking. More time underwater.**

## Equipment characteristics and TIV history

The initial migration creates the three standard equipment families (`Bouteille`, `Détendeur`, `Stab`) and their editable characteristic templates. Category characteristics are stored as JSON on each equipment item; field definitions are stored in `category_attribute_definitions` and can be read or replaced through:

- `GET /api/categories/:id/attributes`
- `PUT /api/categories/:id/attributes` (send an array of `{ field_key, label, field_type, options, required, position }`)

Supported characteristic types are `text`, `number`, `date`, `boolean`, `select`, and `textarea`. Dated TIV inspections can be recorded for any equipment item and are stored as history, with date, comments, and a shared status (`OK`, `NOK`, or `À réviser`). Regulator inspections include pressure and hose/DS checks; bottle inspections include FFESSM and repair details; Stab inspections include the relevant function and condition checks. A `NOK` result marks equipment as needing repair; `À réviser` and a bottle status of `À requalifier` block borrowing. Starting revision moves an item out of stock without changing its prior TIV record. Completing revision requires a comment, marks the condition ready, returns the item to stock, and appends a dated TIV status-change entry when a prior TIV result needs resolution. This preserves the original inspection and records the later status as a separate event. Equipment without a TIV record retains the existing availability behavior. The item inspection view shows its characteristics, TIV moments, and event history. Member records include separate Material team and Qualified TIV technician flags.

The Excel backup includes material-team membership and the complete TIV inspection history.
