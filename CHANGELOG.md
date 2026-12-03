# Changelog

## 0.24.0

Package `crm` 0.14.0 (new package keys: `shareable`, `team`, `below`). Needs the platform's S9-1 and S9-2; it does not load on one without them.
Campaigns' `campaigns_crm` must use `>=0.13.0, <1` for `crm.lead.record_engagement` (a package at 0.14 no longer matches `^0.13`).

- **Sharing and the line.** A Sales User reads, through the reporting line, the leads, deals, activities, quotations, targets,
  enrolments and forecasts of everyone below them, and changes none. A lead, a deal, an activity and a quotation can be shared with
  a person or a sales team (a team's manager and members, until the team is switched off).
- The timeline opens a record as the caller sees it (by a rule, the line or a share), and shows mail filed on a person by address only
  to someone who reaches that record by a rule of their own; reports count what the caller sees, shares and the line included.

## 0.23.0

Package `crm` 0.13.2. Needs a platform with the shared outbox (S13 C1). The interface is rebuilt in the build phase.

- **Today without a connection.** Today keeps, under the workspace's lease, the person's open activities due within the week and the
  deals and leads to follow up, and shows them with a warning when the server cannot be reached. An activity made there, or ticked
  off, is held in the shared outbox with its key and sent in order, once, when the connection is back; what the server refuses is
  listed under Not sent until the person discards it. A new activity carries a `client_ref` (unique), so sent twice it is made once.
  The app has its own worker for `/crm/today` and may be installed on a phone. Deals and contacts stay read-only offline.

## 0.22.1

Package `crm` 0.13.1. No interface change.

- **No placeholder mailbox connections.** The two connections that shipped turned off on placeholder addresses (a shared mailbox and a
  person's own) are gone: a person connects their Gmail or Microsoft 365 mailbox and calendar by sign-in in Mail (Mail 0.36 and later),
  which stores that mail as Communications of its own, and CRM files it on people by exact address as it does any other mail. Nothing is
  migrated (nothing was launched); a connection a workspace saved under one of the old names stays its own. Company details by domain stays.

## 0.22.0

Package `crm` 0.13.0 (unchanged), new package `crm_sign` 0.1.0 and connector `crm-sign`. Needs the same platform as 0.21.0.
No interface change (the action is in the quotation form's actions).

- **Send for signature.** With Sign installed and the package `crm_sign`, a submitted quotation that is still open has Send for Signature:
  it makes the quotation's PDF (kept beside the earlier ones), asks Sign for a request about the quotation through Sign's own operation
  (called as CRM, in the same transaction, once per revision and request), to the address given or the quotation's own, and asks the
  signer for a code sent to their e-mail first. Sign sends it within the minute. Once the customer has signed, the quotation is
  Accepted by the name it was sent to (as when the customer accepts on their link), with a copy of the sealed PDF on it; declined,
  expired, voided or not sendable, the quotation says why and may be sent again. Only the request the quotation waits on is heard, once; a
  quotation that is no longer open when they sign keeps what it is, with the signed PDF on it.
- A sequence step that runs again for one enrolment sends nothing again (test): Mail's create is called under one key per enrolment and
  step, and the gate refuses the second use.
- Tests for the guards of commission statements: a submit queues on the plan's row lock; a statement with nothing new is not submitted;
  a switched-off plan has no new statement.

## 0.21.0

Package `crm` 0.13.0. Needs the same platform as 0.16.0. No interface change (generic forms and CRM Settings).

- **Company details from a domain.** Fill In Company Details on a lead and a prospect (switched on in CRM Settings,
  Look Up Company Details by Domain) queues a job that asks the connection Company details by domain, which arrives
  turned off on a placeholder address with no secret and which a workspace describes for its provider. Only the domain
  is sent: a website's, or for a lead the part after the @ of an address, unless it is one of Public Mail Services
  (a line each in CRM Settings). The answer is outside input and is checked field by field: texts of at most 140
  characters without control characters, an industry only if it is one of the field's options, an employee count into
  the field's own size range, a revenue within bounds, a website that begins with http or https. Only fields that were
  empty when the job wrote (under the record's lock, as the person who asked) are filled. One look-up per record while
  one is queued or running; a provider's no ends the job and writes nothing. No provider ships.
- **A won deal's splits** are changed only by a Sales Manager; a deal reopened is its owner's again.
- **Marketing engagements.** `crm.lead.record_engagement` (a hidden action, for Campaigns through `uses`) keeps that a
  lead opened or clicked a marketing email as a Lead Engagement (Campaigns' key makes it once) and works its score out
  again: Points for an Opened Marketing Email and Points for a Clicked Link in CRM Settings, halved by the activity
  half-life, the newest 200 counted. It never moves Last Touched or Last Contacted.
- **Reports read what the caller reads.** A report refuses a filter or a grouping on a field the caller may not read, uses the
  first grouping they may read when none was chosen (and refuses a caller who may read none), and leaves out the columns of
  fields they may not read, with their values in rows and totals.
- **Mail through Mail's gate.** The package `crm_comms` (needs Mail 0.32 or later with `headers` in its create) lets a
  sequence's mail go out by `comms.communication.create`, called as CRM in the enrolment's transaction once per enrolment
  and step, with the one-click unsubscribe header pair unchanged. CRM no longer links Mail's crate (a test dependency only).
  Without the package a sequence's mail goes through the platform's message channels, as it did where Mail was absent.
- **Contracts.** Every visible action carries its contract (effect, completion, returns).
- Database: a table `e_lead_engagement`.

## 0.20.0

Package `crm` 0.12.0. Needs the same platform as 0.16.0. No interface change (generic forms; the deal form shows
Commission Splits).

- **Commission plans.** A Commission Plan (Sales Manager) has its people, a period (month, or quarter or year of the
  fiscal year), the day deals start counting, an optional pipeline, and tiers: the part of what a person won in a
  period above each tier's start earns that tier's rate. Tiers Are Percent of Target starts each tier at that percent
  of the person's Amount Won target for the period, which is how an accelerator past quota is written.
- **Splits.** A deal's Commission Splits give named people a percent of it; its owner has the rest. A split naming
  the owner, a person twice, or more than 100% in all is refused.
- **Statements state differences.** Make Statements drafts one Commission Statement per person with something to
  state: a line for each deal whose worth to them (amount in the company's currency times their share, won inside
  the plan's dates) differs from what their submitted statements credited, for the difference: Won, Changed, or No
  Longer Won (negative, a clawback). Commission per period is the tiers over everything credited in it, less what
  was stated before. Submitted, a statement stands; cancelled, its lines stop counting and the next one states them
  again. Submitting holds the plan's row lock and refuses when the figures changed since the draft was saved, so a
  deal is never credited twice. A rep reads only their own statements; nobody but a Sales Manager reads plans.
  `crm.commission_plan.make_statements` has a contract. Nothing pays a statement yet.
- Database: tables `e_commission_plan` (with `__tiers`, `__people`), `e_commission_statement` (with `__lines`,
  `__periods`), and `e_opportunity__splits`.

## 0.19.0

Package `crm` 0.11.0. Needs the same platform as 0.16.0. No database or interface change.

- **Kits.** A Product Rule can be Includes: each charged unit of the item comes with so many of another (Qty of the
  Other per Unit, in stock units). A draft quotation whose kits include more of a component than it has on lines at
  a 100% line discount says so in Product Rules Broken (one sentence per component, naming every kit) and is not
  submitted. Add What the Rules Need adds the shortfall as a line at a 100% discount, before the other rules' lines,
  and those count it ("needs a cable" is met by an included cable). The sales order made from the quotation carries
  the same lines at the same prices. A kit at no charge brings nothing (kits do not nest).
- **Add What the Rules Need has a contract**: what it adds (`item`, `qty`, `included`) and what "done" means, for an
  agent calling `crm.quotation.add_rule_needs`.

## 0.18.0

Package `crm` 0.10.0. Needs the same platform as 0.16.0. Interface rebuilt (`ui/dist`).

- **A stage asks for any field.** A sales stage's Other Fields a Deal Must Have lists fields of the deal, each with an
  optional condition (Only If, written as rules are: `doc.amount > 50000`). They are asked of every deal a person
  moves forward into the stage, with or without a record type, beside the six ticks, in the same refusal. Moving
  back, losing and the engine's saves are never held up. A field the deal does not have, or a condition that does not
  compile, is refused when the stage is saved; a condition that cannot be worked out for a deal refuses its move and
  says so.
- **A record type names its stage by record.** A deal type's requirement has When Entering Stage, a link to the stage,
  so renaming the stage keeps it. Rows kept by name match by name as before until the type is next saved, when a name
  exactly one stage answers to becomes that stage. A requirement may carry Only If too. A lead's type names a status,
  never a stage; a stage outside the type's pipeline is refused.
- **The record type editor** chooses a deal's stage from the stages themselves (an old row shows "(by name)" until
  another is chosen) and has Only If on each requirement.
- Database: table `e_sales_stage__required_fields` (rows of the new Stage Requirement); the record type's requirement
  rows gain `stage` and `only_if`.

## 0.17.0

Package `crm` 0.9.0. Needs the same platform as 0.16.0. No interface change (the prospect form shows Allow Duplicate).

- **A lead is checked against customers, contacts and prospects.** A person entering a lead whose email or phone is
  already an open lead's, a customer's, a contact's or a prospect's (not the lead's own prospect) is refused and told
  which, unless they tick Allow Duplicate. A lead repeating a converted, lost or junk lead is still saved and linked
  to it. Forms, mail and integrations (the engine) are never refused. A converted lead being edited is not checked
  against its own customer.
- **A prospect is checked.** Another prospect with the same email, phone (its last ten digits) or website domain, or
  a customer with the same email or phone, refuses a prospect a person enters or whose email, phone or website they
  change, unless they tick Allow Duplicate (decided save by save).
- **A refusal names only what you may open.** It used to print another rep's lead number and name to anyone; now
  someone who may not open the match is told that one exists and to ask their manager.
- Database: `e_prospect` gains `phone_key`, `website_key` (both indexed) and `allow_duplicate`, and `email` is indexed.
  Existing prospects are matched by email at once, and by phone and website once they are next saved.

## 0.16.2

Package `crm` 0.8.1. Needs the same platform as 0.16.0. No database or interface change.

- **Only the customer answers.** A quotation's Accept, Decline and Ask a Question are the customer's, on their link (or
  a portal role an administrator gives them). A person of the workspace pressing one, its administrator included, is
  refused: they record the customer's answer with Accepted or Rejected, which need the right to submit. Ask a Question
  is answered by the app now (the same task for the owner, and the owner told), so it can refuse a member.
- **Create Opportunity needs the right to change the lead.** It sets a new or contacted lead Qualified; someone who only
  reads the lead could do that before.

## 0.16.1

Needs the same platform as 0.16.0.

- **A marketing mail is not a touch.** A sent mail whose `purpose` is Marketing (a Campaigns newsletter, say) is still filed on the person it went to, so it shows on their timeline, but it is filed on no deal and sets neither the lead's Last Touched nor the deal's Last Activity. The untouched-lead, quiet-deal and no-next-step reminders keep firing for people on a marketing list. A mail with no `purpose` is treated as before.

No database or interface change.

## 0.16.0

Needs Ferrum 0.4.0 (apps' upkeep runs one workspace at a time, on whichever replica is free).

- **Upkeep is one workspace's.** `maintenance(k, tenant)` expires quotations, tells reminders, scores leads again, finishes meetings, runs sequence steps and takes forecast snapshots for the workspace the platform hands it; the list of workspaces is the platform's. Each step still logs a failure and lets the others run, and the first failure is now returned, which the platform keeps on the workspace's row.

No database or interface change.

## 0.15.2

Needs the same platform as 0.15.1. Interface unchanged. Database change: the package's SQL is one file, `007_filed.sql`
(`crm_filed`, `crm_filed_mail` and `crm_sequence_mail`; no more `009_filed_mail.sql` and `010_sequence_mail.sql`). No
installation was ever made from them: a development database that applied the old files needs resetting. The suites run
on today's platform, ERP and Comms.

## 0.15.1

Needs the same platform as 0.15.0. No database change. Interface only, `ui/dist` rebuilt with Ferrum-Frontend `06bd1a2`.

- The two routes to the screens apps no longer have (`apps/:app/settings`, `x/:app/:page`) are gone.
- The page starts through the frontend's `mountApp`; the interface lint has no baseline file any more.

## 0.15.0

Package `crm` 0.8.0. Needs the same platform as 0.14.0. No interface change.

* **An approval is held to the digest of what was approved, alone.** Approving a quotation has written Approved As (the
  digest of its party, lines, additional discount, taxes, currency, terms and validity) since FEO-025. The hidden
  Approved Total and Approved Discount, and the check against them for a quotation approved before the terms were kept,
  served only approvals no installation holds: they are gone. Any change to the terms still needs approving again.

Tests: nothing proved the fallback alone (every approval in the suites carries its digest); the suites pass unchanged.

## 0.14.0

Package `crm` 0.7.0. Needs the same platform as 0.13.6. No interface change. The package's SQL reads as its final
schema: a database is made afresh from it (nothing was ever installed from the files that went).

* **No upgrade history in the package SQL.** `001_open_stage`, `002_lead_keys`, `003_touch_dates`, `004_pipelines`,
  `005_quotation_revisions`, `006_account_contacts` and `008_link_lines` only brought records of earlier releases up to
  date; they are gone. Everything they filled is kept by the engine for every record it makes, and a new workspace's
  pipeline and stages come from the package's seed. The columns `011_filed_mail_open` added are in the table
  `009_filed_mail` makes.
* **Quotations no longer answer Mark Viewed**, which only 0.12.0's package invoked: the platform's opened event marks a
  quotation viewed, as since 0.13.0.

Tests: the suites' upgrade sections went with the files they ran; what they also proved stays (a lead's stored mobile
key, each revision naming the next, a contact's link to its customer, the seeded pipeline holding every deal, a
cancelled quotation's revoked link in its history).

## 0.13.6

Two faults from the second browser walk, in the package only (no new interface build).

* **The company is on screen where it is needed.** Lead and Opportunity kept their required Company far down (Opportunity's in a collapsed section), so the first Create was refused for a field nobody could see. It is now in the first section of both (Quotation and Forecast already had it there; Campaign and Sales Target have no layout). It still fills itself from the person's default company, else the workspace's only company, so a one-company workspace never meets the refusal. A test walks every CRM entity: a required field in a collapsed section, or a company outside the first section, fails it.
* **A contact is made from the top of its form.** The first section now holds the name, then Emails and Phones, whose first row is the primary one (the primary email and phone are filled from it, as before, and an erasure reaches them). Primary Email and Primary Phone, read-only and shown as "-" on a new record, are no longer on the form (the list still shows them).

## 0.13.5

* **The call composer's Minutes field is no longer cut off** at narrow widths: the composer's foot wraps. Found by the first browser walk.

## 0.13.4

Two faults from the first browser walk. Nothing is changed on the server.

- **Forms that never rendered.** `/e/Lead/new`, `/e/Contact/new`, `/e/Customer/new`, `/e/Prospect/new`, `/e/Quotation/new`, and the page of a quotation not yet submitted stayed on "Loading…" for good. CRM's own screens were routes of their own (`e/Lead/:id`), and when they handed over to the platform's generic form, that form read the entity from the address and found none, so it never asked for its metadata. Every record is now one route, `e/:entity/:id`, that picks CRM's screen for the entity or else the generic form (so an entity with no screen of its own opens it). The route table is in `routes.tsx`, and a test mounts it.
- **Start my forecast.** A forecast is for a company: the button sends the person's default company, the workspace's only company, or asks which one in a dialog where there are several (and says so plainly where there is none). A refusal is shown as its reason, never as the validation wording.

## 0.13.3

The screens that 0.13.2 listed, built with Ferrum-Frontend (its checkout at `gapui/ferrum/web`). Nothing is changed on the server.

- **Resume.** A stopped person in a sequence has a Resume button (`resume_enrolment`), not offered for Opted Out or Bounced. When the server refuses (the lead is closed, they asked not to be mailed, the step is gone) its reason stays in view above the list, as it words it, until the next try. A double press sends once.
- **Allowed Stages.** The record type's editor lists the open stages of the deal's pipeline (those of every pipeline, with the pipeline named, while the type has none) to tick; none ticked allows all, and a closing stage is never offered because it is never held up. A tick left over from another pipeline is shown and can be unticked. A lead's type has none.
- **A prospect's page** has the quick actions: a note, a call or a task is an Activity with `prospect`, and the page's own Log a call sets it too. Write and Schedule are not offered on a prospect (nothing says Mail and the calendar take one as the record).
- **The timeline.** A filed hosted message links to `/mail/{mailbox}/{email}`, and does not link when it has no mailbox (before, it linked to a page that does not exist).
- **Sequence steps.** The template picker marks promotional templates and says they need `{{ opt_out }}` in the body; a chosen promotional template is read, and one whose e-mail lacks it in any language is flagged, with a link to edit it. Someone who may not list templates types a key, is told the same, and the check is not made for them (reading a template is for administrators).

Not in this release: the screens were not run against a server; 12 new words are in English until translated into Arabic and Hindi, and one translated hint (the template key's) was reworded and is English again. The entry script is 196.1 KB of 200 KB, as it was.

## 0.13.2

Sequence mail and opt-outs, and what the 0.13.1 screens could not do. Needs a platform with `messages::render_for` (App API 0.3.4); `app.yaml` says `>=0.3.4, <0.4`. One migration (`011_filed_mail_open.sql`) is applied at startup; an administrator updates the app for the new fields and action, and nothing breaks before they do.

- A sequence's message is rendered by the platform for the person (`messages::render_for`) and sent through Mail. A promotional template carries the platform's opt-out link wherever it writes `{{ opt_out }}`, and the mail carries `List-Unsubscribe` and `List-Unsubscribe-Post` as Mail's typed headers (Mail sends them through an email account of the workspace; through the server's own mailer Mail keeps them on the message but cannot send them). The platform decides who may be mailed: an address that opted out, one whose opt-out was kept as a digest when its person was erased, or whose processing is restricted, is refused, and the enrolment stops with the reason Opted Out. CRM no longer reads the opt-outs itself. Whether a step is held up follows its template: a sequence has no kind of its own, a promotional template is stopped by an opt-out and an operational one is not (before, every message step was). Following the link ends the sequence at its next step, before anything is sent.
- Resume (action on an enrolment): goes on from the step it stopped at, its wait counted again from now (working days on the sequence's calendar). Refused, saying why, when they opted out or their address bounced, when the lead is converted or closed or they asked not to be mailed, and when the sequence was changed so that the step is no longer there.
- Record types list the stages a deal of the type may enter (Allowed Stages; empty: all, so nothing changes). A stage that closes the deal is never held up, and neither is what the engine does.
- An Activity has a Prospect: set directly or taken from its lead, contact or deal, and on the prospect's timeline.
- The timeline row of a filed hosted message carries `details.mailbox` and `details.email`, which open it in Mail at `/mail/{mailbox}/{email}`. Messages filed before this have neither.

## 0.13.1

The interface for what 0.8.0 to 0.13.0 added on the server. Nothing in the server, the package or the connector changes.

- A record's workspace, one page for a lead, a contact, a deal and an account (a customer's or a prospect's): its key facts (a mail that came back undelivered, do-not-call and unsubscribed are said at the top), quick actions to log a note, a call or a task and, where Mail and the calendar are installed, to write or schedule from the record, the timeline from CRM's route (mail, calls, meetings, notes, tasks, quotation events, orders, stage changes, tickets and bookings) filtered by kind and read in pages, an open task ticked off from it, and what relates to the record. A lead is at `/e/Lead/{id}` and a contact at `/e/Contact/{id}`; their full forms, with their actions, are at `/f/`. A deal's page and an account's now use it in place of their own story and latest activities.
- A submitted quotation's page (`/e/Quotation/{id}`; its form is the other tab, and a draft or a cancelled one is the form): Send to Customer with the message the customer is mailed (the platform's preview, which is for administrators) and the customer's page as CRM Settings have it shown before anything is sent; where it stands (Sent, Viewed, Accepted or Declined, each with its moment); the name the customer typed and when, their reason for declining and their questions, from the history's link entries; the links that are out, each of which can be revoked.
- Sequences (`/e/Sequence/{id}`): the steps in order (a message from a template, a task or a call for the owner, each after a wait in working days), the rules that stop it, and the people in it with where each stands, why one stopped (replied, booked a meeting, converted, closed, opted out, bounced, stopped by its owner), and a stop. People are enrolled from the sequence, from a lead's or a contact's page, or from a list's selection.
- Forecast (`/forecast`): a period (a month, a quarter or a year) with each owner's line for every forecast category beside what their deals expect, the owner's call to type and submit, the manager's call to adjust, reopen, the team's roll-up, and the trend of the snapshots, in the workspace's currency.
- Record types (`/e/RecordType`): listed by what they are for, edited with the type's fields and stages chosen from the deal's or the lead's own, each default typed in as its field takes it.
- CRM Settings and Email Bounced On are unchanged: the settings form already groups the 0.12 and 0.13 settings, and the lead's and the contact's forms show the day a mail came back, now also at the top of their pages.
- Not here, for lack of a route: resuming a stopped enrolment (the server only stops one), and a preview of the customer's page as the platform draws it (the page is drawn from the same settings).
- Rebuilt with Ferrum-Frontend 593b162. The words of the new screens are in the Arabic and Hindi catalogs in English until someone writes them.

## 0.13.0

What 0.12.0 had to work around, now that the platform (action links, connections) and Mail (0.20) offer it. Needs a platform with the signed-link work of BD-38 and Mail 0.20 where sequences should go through Mail. Two database tables arrive at startup (`009_filed_mail.sql`, `010_sequence_mail.sql`) and one migration (`008_link_lines.sql`); an administrator updates the app for the new fields and connections, and nothing breaks before they do.

Quotation links on the platform's calls:
- A quotation's links are ended by the platform's own call (when it is sent again, answered or cancelled), recorded in its history.
- A link now lasts through the quotation's Valid Till (the link's `until`), not a fixed 90 days; it still never outlives the platform's 90 days, and a quotation cannot be sent past its validity.
- Viewed is set when the platform says the customer first acted on the page (its `opened` event). A link that has since ended (sent again, answered) does not view it. Reading the page alone views nothing, so a mail scanner cannot.
- The customer's page shows the lines through the link's columns (item, quantity, rate, amount). The hidden Lines Text field and the hidden action Mark as Viewed are gone from the package. Links sent by 0.12.0 keep working: the migration points their page at the lines, they still expire with the quotation at the upkeep (they have 90 days and no `until`) and are revoked when it is cancelled. A workspace not yet updated keeps its old package and still works, because CRM still answers the old action.

Hosted mailboxes file by themselves:
- Mail raises `MailMessage.received` and `.sent` for a mailbox whose owner allowed filing (Mail decides; CRM reads no mailbox). Each message is filed by exact address on the first of contact, lead, customer or prospect, and on their newest open deal, under the same CRM Settings as a Communication (File Mail and Calls to Their People; Make a Lead of an Unknown Sender), once however many times or at once it is told. It shows on the timeline as an email (subject, other party, time: never a body) and a reply from them ends their sequences. Erasing the person's address removes what was filed.

A mailbox and a calendar at an outside provider (CR-2), as far as configuration reaches: two connections arrive turned off, with placeholder addresses and no scopes: the workspace's shared mailbox (a pull of message headers every 15 minutes onto Mail's communications, which CRM files as above) and a person's own (operations only). `docs/connections.md` says what works end to end, what a workspace or a pack supplies, and what the platform's connections cannot yet express (the personal one cannot be pulled; events cannot be pulled without inviting every guest again; and more).

Sequences send through Mail:
- Where Mail is 0.20 or later, a message step goes out through Mail's app sending: the template rendered for the person, Reply-To the owner, threaded under what the sequence sent them before, its Message-ID kept with the enrolment. Without Mail it goes through the platform's channels as before.
- A reply (or any mail from them) ends the sequence as before, but an automatic answer (Auto-Submitted, an auto-response marker, bulk or list mail) is not them replying. A bounce (a failed recipient, a delivery report, the mail system's own sender, or an answer to a message the sequence sent) stops the sequence with the reason Bounced and marks the address (Email Bounced On, on the lead and the contact); nothing more is sent to it.
- Someone in the platform's marketing opt-outs for e-mail is not sent to: the sequence stops with Opted Out before the step.
- New: the stopped reason Bounced; Email Bounced On on a lead and a contact.

## 0.12.0

For a team that lives in mail, calls and quotations.

A quotation the customer can read and accept:
- Send to Customer, on a submitted quotation, makes the quotation as a document, a signed link and a message from the template Quotation sent to the customer (Settings, Messages: a workspace edits the wording; the package's `crm.quotation_document` is the document), mails it with the document attached, and marks the quotation Sent. Sending again ends the links sent before.
- On the link the customer reads what CRM Settings allow (the lines and totals, the totals only, or neither: Customer's Page Shows), accepts by typing their name, declines with a reason, or asks a question, which becomes a task for the quotation's owner and a notice to them. A one-time code before an answer is a setting. Their answer is on the quotation (the name they typed, the day and moment), in its history as `link:` entries, and ends its links. The link ends with the quotation: when it expires, is cancelled to be revised, or is answered. Past its validity nothing is accepted.
- A quotation is Viewed between Sent and an answer. Nothing in the platform tells CRM yet that the page was opened, so today Viewed is set when the customer asks a question or answers, or by the action Mark as Viewed (hidden: a platform event that a page was opened would call it).
- Order an Accepted Quotation (CRM Settings, off by default) makes the draft sales order when a quotation is accepted, as Create Sales Order does; what the order refuses leaves the quotation accepted.
- New fields on a quotation: Viewed At, Sent At, Answered At and Name the Customer Typed (in the erasure of a person's data with their reason).

One timeline (`GET /api/app/crm/timeline/{entity}/{id}`, for a lead, contact, prospect, customer or deal): activities, notes, Mail's communications, calls and meetings, a deal's stage changes, quotations created, sent, viewed and answered, orders, and Support's tickets and Bookings' bookings where those apps are installed, newest first, in pages, filtered by kind, each source read with the caller's own rights. The shape is in `src/timeline.rs`.

Mail, meetings and calls on the right record:
- A mail or a call in Mail's communications whose other party's address (or the last ten digits of its number) is a contact's, a lead's, a customer's or a prospect's is filed on that record, and on the newest open deal that names them, else their customer's (CRM Settings, File Mail and Calls to Their People, on). Matching is by the whole address or number, never by name. Mail from someone nobody knows can make a lead (Make a Lead of an Unknown Sender, off); automatic senders never do.
- A calendar event with a guest who is a known person makes a meeting activity on their record (and their deal), which moves with the event, is cancelled when it is cancelled, deleted or the guest taken off, and is done once it has ended.
- Not here: connecting a person's hosted mailbox or calendar at a provider.

Sequences: timed steps for a lead or a contact (send a message from a template, a task or a call for the owner, waits in working days on a business calendar), enrolled by Enrol in Sequence on a lead or contact (a list's selection runs it for each) or by anything creating a Sequence Enrolment; a person is in a sequence once. It stops when they reply, book a meeting, are converted or closed, ask not to be mailed, or the owner stops it.

Forecasts: a person's call for a period by forecast category, from their deals, submitted; the manager of their team sets another figure beside it (both kept); reopening clears the manager's. CRM takes a snapshot of each owner's forecast every few days (CRM Settings), and two reports, Forecast History (week over week) and Forecast against Closed.

Record types, for deals and leads: a type picks the deal's pipeline, fills in fields left empty when one is made, and asks for fields before a stage or status.

Upgrading: nothing to do. Quotations sent before keep their status; new fields are empty on them.

## 0.11.2

Rebuilt with Ferrum-Frontend 9e7190c, the design system as tuned after the landed build was reviewed. The left menu's icons are chosen so that none repeats on more than three rows and each fits its row; their drawings load beside the first page instead of inside it, so the page starts lighter; a row that scrolls sideways fades at the edge where there is more, in every browser and with reduced motion; a printed record leaves out empty fields and keeps its totals with the table; menus and popovers sit inside the page's landmarks for assistive technology; a selection bar folds what does not fit into More on a narrow screen. Nothing else changes.

## 0.11.1

The interface follows the upgraded design system, rebuilt with Ferrum-Frontend 76c4fad. Text uses the kit's type roles (nothing under 12px) and controls its height tokens; loading shows skeletons shaped like what is coming; empty, no matches, denied, offline and failed are told apart; status colours come from stored state ids. The interface check now runs the UI lint against an empty baseline. The board loads behind a board-shaped placeholder and offers to clear a search or owner filter that hides every deal.

## 0.11.0

For a sales team switching CRMs: their accounts, teams, targets and consent as they kept them.

Accounts:
- A customer has an Account Owner, a Territory and a Parent Account; a prospect a Parent Account besides its owner and territory. A parent that would put an account under itself is refused. Who may read a customer does not change: an accountant or a support agent reads every customer as before.
- Converting a lead into a new customer gives it the lead's owner and territory; converting onto an existing customer leaves its own.
- When someone leaves and an administrator names who takes over, the customers they looked after go to that person, with their leads, deals, quotations, activities and prospects, as before.

People at several companies:
- A contact can be at several customers and prospects (Contacts at Accounts), each with their title or role there, from and until when. One customer they are still at is the primary, and it is the contact's Customer, so everything that reads it reads it as before; setting a contact's Customer makes it their primary.
- Moved to Another Company, on a contact, ends their link to their main company on the day given (today when none) and starts one at the new company with their title there; their Customer and designation follow, and the history stays. Changing their Customer by hand does the same, or only changes the primary where they are at both. The same person twice at the same company at once is refused.

An account's page:
- In CRM, a customer and a prospect open on their page (from CRM's Customers and Prospects, and from a deal's crumbs): its owner, territory and parent, its people now and before, the accounts under it, its open deals with their stages and worth, quotations, and where ERP is installed its orders, invoices and what it still owes, where Helpdesk is its open tickets, with the latest activities; Log a call, New deal and New quotation. Each section shows only what the person may read, and only where its app is installed. Its full form is a click away.

Teams and territories:
- A manager sets up Sales Teams (CRM's menu): a manager and members; a person can be in more than one. A lead, deal, quotation or activity is its owner's first team's (by name) unless a person chooses another of theirs; a new owner brings their team.
- A team's manager, as a Sales User, sees and works the team's leads, deals, quotations and activities, and nothing of other teams'. A manager who should see everything keeps the Sales Manager role.
- A territory's Sales People see and work the leads and deals in it and in the territories under it, besides their own. Taken off it, they no longer do.

Targets:
- A manager sets Sales Targets for a person or a team: a month, a quarter or a year (quarters and years follow the fiscal year, from any day of it), an amount won in the company's currency or a number of deals won, in every pipeline or one. A second target for the same people, measure and pipeline over the same days is refused, naming the first.
- Sales Targets (a report in CRM's menu) gives each target, what was won towards it (deals won by the day they were won, in the company's currency; a team's, its members'), the gap, and the open deals expected to close in it as Commit and Best Case, as the forecast counts them. A sales user sees their own targets and their teams'.

Consent:
- A lead and a contact keep, for calls and for e-mail apart, whether they may be contacted (Do Not Call; Unsubscribed, which other apps read as before), since when (dated when it changes) and how it was given or withdrawn. Converting a lead carries it to the contact it makes; onto an existing contact, a refusal on the lead stands.
- A call logged or planned to someone on do-not-call (its contact, its lead, or its deal's primary contact) needs its Reason for Calling. The deal's page and the account's page mark people on do-not-call and ask for the reason; My work marks such calls; the lead's and the contact's forms show it beside their phone.
- A personal-data erasure takes when and how consent was given or withdrawn, the reason of their calls and their titles at companies; the refusal itself stays, so that they are not called or mailed again.

Merging and scoring:
- Prospects can be merged, as leads and customers can: their deals, quotations, leads and people follow the one that stays. Contacts are the platform's and are not merged from CRM yet.
- A manager sets Lead Scoring Rules (a field of the lead, a comparison, points, negative to take some away) and, in CRM Settings, what a done call, meeting or email adds (10 points, halving every 14 days, out of the box). A lead's Score, sortable and filterable, and Why This Score are kept as it and its activities change, and every day as its activities age.

For data already there:
- Customers keep no owner, territory or parent until someone sets them.
- Each contact with a customer gets one link to it, the primary, with their designation as their title and no start date; one with a prospect, a link to it (sql/006_account_contacts.sql).
- Leads, deals, quotations and activities have no team until a team is made with their owner in it: they then join it.
- Nobody is on do-not-call, and no consent has a date, until someone says so.
- Open leads are scored by the maintenance run, a batch at a time, and again whenever a rule changes; until then they have no score.

Rebuilt with Ferrum-Frontend 56e3e0b, its new names and words in Arabic and Hindi (101 names and 26 words each), translated by the model, to be reviewed by native speakers.

## 0.10.0

For a sales team switching CRMs: their pipelines, quotations and forecast as they kept them.

Pipelines:
- A workspace has several pipelines (CRM's menu, Pipelines), New Business and Renewals say, each with its own stages, probabilities and won and lost stages; a stage's name is unique within its pipeline, so both can have a Proposal. One pipeline is the default: making another the default makes it the only one.
- A deal is in one pipeline, and its stage is one of that pipeline's. A deal made with neither goes to the default's first open stage; one made in a stage is in that stage's pipeline. Another pipeline chosen for a deal puts it at that pipeline's first open stage, unless a stage of it is chosen with it; the deal's story says so.
- The board shows one pipeline at a time, with a way to switch where there are several, and remembers the one last shown on the device. The Sales Pipeline, Sales Forecast, Win Rate, Sales Cycle and Lost Reasons reports take a pipeline; without one, stages are named with their pipeline.
- Won, lost, Reopen, an order winning a deal and its cancellation reopening it keep to the deal's pipeline.
- A pipeline or a stage that deals stand in is neither disabled nor deleted, and the refusal says how many (open ones, for disabling). The default pipeline is not disabled or deleted. A pipeline no deal stands in is deleted with its stages.

What a stage asks:
- A manager can tick, on a stage, what a deal must have before it enters: an amount, an expected close date, a primary contact, a next step, at least one line, a submitted quotation. Moving a deal forward into it, from the board as from the form, or making one in it, without them is refused, naming what is missing. Moving back in its pipeline, losing it, reopening it and an order winning it are never held up.

A deal's people and lines:
- A deal has contacts with their buying roles (Decision Maker, Influencer, User, Finance, Legal, or the workspace's own Buying Roles) and one primary, which stays the deal's Contact, so its quotations and reports read it as before. A contact can be on many deals. The deal's page lists them, the primary first.
- A deal has a price list (its customer's, else the first selling price list, as a quotation's), and its lines a unit and a discount. A line's rate is the item's price in that list, in the deal's currency (through the company's currency from a list in another), when the item is chosen, or its unit, the list or the currency changes while its rate was left as it was; a rate a person types stays theirs. Create Quotation carries the price list, units, rates and discounts over unchanged (no pricing rule changes what was discussed).

Quotations:
- A submitted quotation can be marked Sent, then Accepted, or Rejected with a reason, by whoever records the customer's answer (who and when are kept). A sent quotation expires past its validity as an open one does; an answer stands past it. An order is made from an open, sent or accepted one as before; a rejected one is refused, saying when and why it was rejected, as an expired one says when it expired. Rejecting a deal's only live quotation leaves the deal open: another revision may follow. Mark as Lost still loses the deal with its last live quotation.
- Cancelling and amending a quotation makes its next revision: Revision 2, 3…, Revises the one it replaces, which shows Replaced By. Lists and the deal's page show the latest revision first. A revision is approved again where an approval rule asks, as 0.7.0 requires.
- E-mailing a quotation from its record does not mark it Sent: the platform only writes a comment on the record then, which an app cannot tell from one a person typed. Mark it as Sent when it goes out.

Forecast:
- A deal has a Forecast Category (Pipeline, Best Case, Commit, Omitted): its stage's unless a person sets one. A manager sets each stage's; won deals count as Closed.
- Sales Forecast gives, for a period, by owner (or by month) and in total: what was won in it (Closed, by the day it was won), and the open deals expected to close in it under Commit, Best Case and Pipeline, with their weighted amount; Omitted deals are left out. Open deals with no expected close date are counted apart, as before.

For data already there:
- Each workspace gets one pipeline, Sales Pipeline, its default, holding every stage it has and every deal (sql/004_pipelines.sql); nothing else changes. A stage's name is unique within its pipeline from now on.
- Stages already there have no forecast category, and count as Pipeline until a manager sets one; new workspaces' Proposal is Best Case and Negotiation Commit.
- Requirements apply from when a manager sets them, and only to moves made then; deals standing in a stage already are left there.
- A deal keeps its contact; it joins the deal's contacts as the primary the next time the deal is saved. Its lines keep their rates, and its price list is filled when it is next saved.
- Quotations already there are numbered from the amendments the platform recorded: revision 1, then one more for each amendment, each linked to the one it revises and the one that replaced it (sql/005_quotation_revisions.sql). Their statuses stay as they are.
- The Sales Forecast report is by owner unless asked by month; it counts won deals by the day they were won, not their expected close date.

Rebuilt with Ferrum-Frontend 56e3e0b, its new names and words in Arabic and Hindi (64 names and 5 words each), translated by the model, to be reviewed by native speakers.

## 0.9.0

For a sales team switching CRMs: leads shared out by rules, reminders so nothing slips, and the reports a manager asks for at the end of the month.

Leads shared out by rules:
- A manager sets Lead Assignment Rules (CRM's menu): which leads a rule takes (a source, a territory and those under it, a campaign, a company; empty is any; and whose: leads that arrive by themselves, or also leads people enter or import without an owner), its people, and how it shares them out: In Turn, or to whoever holds the Fewest Open Leads (new, contacted or qualified). Rules are tried by their Order; the first that takes the lead and has an active person gives it.
- Every rule takes the leads that arrive by themselves: from a form, a mail or an integration. A lead a person enters by hand, or imports, without an owner is theirs, as before: a rep prospecting all day neither picks themself on each lead nor loses one by forgetting. A rule set to take also the leads people enter or import without an owner shares those out too; reps then choose themselves as owner to keep a lead they enter. An owner someone chose is never overridden.
- Inactive people are skipped, and a rule whose people are all inactive passes the lead on. Two leads arriving at once go to two people: the turn is kept on the rule (Last Given To), under a lock.
- Assigned By Rule says which rule gave a lead its owner; a person changing the owner later clears it. Assign by Rules gives a lead with no owner, or whose owner left, to whom its rules choose (any enabled rule, whoever asks), its history recording who asked; a lead with an active owner is refused.
- The new owner of a lead is told (Leads given to you, in the bar and by email unless they chose otherwise).

Reminders and My work:
- Home's My work lists each person's CRM work: their open activities due today or overdue, and their leads and deals whose follow-up is due, each linking to its record.
- The maintenance run tells an owner of an activity overdue, a new lead nobody has logged or planned anything on, an open deal with nothing done on it lately, and an open deal with no open activity, next step or follow-up date. Each is told once, and again only when it happens again (an activity moved and overdue again, a deal worked on and quiet again). It goes to the owner as the record stands; an owner who left is told nothing, and the owner it is handed to is. Closed, won, lost and converted records raise nothing. Each person can switch each kind off in their notification settings.
- A manager sets when, in CRM Settings: an activity 1 hour past due, a new lead untouched for 24 hours, a deal quiet for 14 days, a deal without a next step for 1 day, out of the box; zero switches one off.

What they stand on:
- A deal shows In Stage Since and Last Activity, and a lead Last Touched, kept as activities are logged or completed (a call logged after the fact counts when it happened, as Last Contacted already did) and as the stage moves. The deal's page says how many days it has stood in its stage and when something was last done.
- A call keeps its Outcome (reached, no answer, left a message, busy, wrong number) and its Duration; Mark as Done takes both, and the next follow-up for its deal (else its lead) in the same step, as logging a call from the deal's page does.

Reports, in CRM's menu:
- Win Rate: deals won against lost in a period, by owner, source or month, with the amounts won and lost and the average won deal. Deals closed with no outcome (Closed) count as neither.
- Sales Cycle: won deals' days from opening to winning by owner (average, shortest, longest), or the days each stage held them on the way, from their history.
- Lost Reasons: lost deals by reason, their count, amount and share, with the competitors named on them.
- Activity by Person: calls (how many reached someone, and their minutes), meetings, tasks and emails done by each person, by month, week or day. Notes are not counted; activities belong to no company, so the company chosen gives the report its period only.

For data already there:
- Deals get In Stage Since from the last stage change in their history (else when they were made), and deals and leads Last Activity and Last Touched from their latest done activity (sql/003_touch_dates.sql); those with none keep none, and a deal's quiet time counts from when it was made or last moved.
- What is already overdue, untouched, quiet or without a next step when the release arrives (by the default times) counts as told, so nobody is flooded on the first run; each is told when it happens again.
- Leads already there keep their owners; rules apply to leads that arrive from now on, or through Assign by Rules. Lead Owner no longer shows the person entering a lead before saving: left empty, it is filled with them on save, unless a rule takes leads people enter.

Rebuilt with Ferrum-Frontend 56e3e0b, its new names and words in Arabic and Hindi (426 names and 82 words each), translated by the model, to be reviewed by native speakers.

## 0.8.0

For a sales team arriving from another CRM: the everyday situations and the common corrections work.

The same person entered again:
- A lead whose email, phone or mobile is an open lead's is refused, naming that lead. Phones compare by their national part (digits only, leading zeros dropped, the last ten of a longer number), so 098450 00001, +91 98450 00001, 0091 9845000001 and 9845000001 are one number; a shorter number matches only itself, two countries' numbers that share their last ten digits match too, and blank values or fewer than six digits never match. Ticking Allow Duplicate saves it all the same (two people sharing one mailbox), linked to the lead it repeats as Duplicate Of, to merge later or keep apart.
- A match with a converted, lost or junk lead never blocks: the person who comes back is saved as a new lead, linked to the old one.
- An enquiry from a form or a mail is never dropped: it is saved and linked to the lead it repeats (a lead with a known address was refused before, and Comms and Forms only logged it). An integration calling the API as a person ticks Allow Duplicate to do the same.
- A double submit still makes one lead, now for the phone numbers as well as the email.

Converting a lead:
- Convert to Customer takes an Existing Contact as well as an existing customer (the contact's customer when no customer is chosen). Onto an existing customer, one of its contacts with the lead's email or phone is taken rather than duplicated.
- With neither chosen, a customer or contact that already holds the lead's email or phone refuses it, naming them: choose one, or tick Create New Anyway.
- The lead's need and notes go on with it, as a note on the story of its latest deal.
- Undo Conversion on a converted lead gives it back its earlier status, its deals, quotations, activities, contacts and addresses, and removes the note, customer, contact and address the conversion made. It is refused while a quotation of the lead or its deals is ordered, or while another record (an order, an invoice, a payment, another lead, another deal) refers to what it made, naming that record; nothing is undone then. A lead is undone once, and can be converted again.

Deals:
- Reopen on a won, lost or closed deal takes it back to the stage it last held open, with that stage's probability; its close date and loss reason leave the live fields and are written on its story as a note. It is refused while a quotation of the deal is ordered (cancelling the order reopens it, as before). The deal's page has Reopen; the board links to the won and the lost deals.
- A deal and a quotation can be for a Prospect, an organization with or without leads. When one of its leads is converted, the prospect's deals and quotations move to the customer it became; until then a sales order waits for it.

Placement and access:
- CRM's menu lists Product Rules and Campaign Attribution; the create menu offers Contact, Quotation and Activity as well as Lead and Deal.
- Sales User reads, edits and creates customers, and reads customer groups, as ERP's selling gives them: without ERP, a rep could neither open Customers in CRM's menu nor convert a lead.
- A personal-data erasure also takes a lead's organization, address, need and notes, a prospect's email, phone and notes, and the subject and details of the activities on the person's lead or contact.

For data already there:
- Leads converted before this release kept no record of what converting them made: undoing one gives the lead back its records, and leaves its customer, contact and address in place.
- Deals open when the release arrives remember the stage they stand at (sql/001_open_stage.sql); deals already won or lost reopen at the first open stage.
- A lead keeps its phone's and mobile's national part (indexed, so the check stays quick for an import of many leads); leads already there get theirs from sql/002_lead_keys.sql.
- Leads that already share an email or phone are left as they are; the check runs when a lead is created or its email or phone changes.

Rebuilt with Ferrum-Frontend 56e3e0b, its new names and words in Arabic and Hindi (345 names and 71 words each), translated by the model, to be reviewed by native speakers.

## 0.7.0

A quotation's approval is of its terms (FEO-025), kept as Approved As:
- the party;
- each line as quoted (item, unit, quantity, price, discount and rate);
- the additional discount, taxes, currency, terms and validity.

Any of them changed, it is approved again: a later validity or other terms are another decision, as another total or discount was before. A draft approved before this release is still held to its total and discount alone.

What is made from a quotation keeps what it quoted:
- A sales order made from one is refused at submission when a line's item, unit or price, or the order's additional discount, currency or taxes, is not what the quotation quoted. Fewer may be ordered, as before.
- An invoice line made from such an order keeps the quoted price too.
- A credit note gives back what was billed.

Rebuilt with Ferrum-Frontend 69de8aa, with Approved As named in Arabic and Hindi.

## 0.6.17

The reports it defines in code (their titles and parameters) have names in Arabic and Hindi too, with its models' and manifest's (324 each in ui/src/locales/names). Translated by the model, to be reviewed by native speakers.

## 0.6.16

Rebuilt with Ferrum-Frontend 43d7779: the names of its models, fields and manifest in Arabic and Hindi (315 each in ui/src/locales/names, which the platform serves to every page of the workspace, so a record's labels, the launcher and the bar read in the person's language), and the sentences its pages still showed in English (split around a link or a figure, built in code from a template or word by word) whole and translated (67 words each in ui/src/locales). Translated by the model, to be reviewed by native speakers.

## 0.6.15

Rebuilt with Ferrum-Frontend 046a3a2: the sentences its pages built in code (counts, dates, what a toast or a screen reader says) go through t() too, as whole sentences where code chose a word, and carry built-in Arabic and Hindi (62 words each in ui/src/locales, translated by the model and to be reviewed by native speakers).

## 0.6.14

The assistant knows what its records mean in its pages (contributes.shell.assistant): their states, what counts and where figures come from, with questions it suggests asking there.

## 0.6.13

Rebuilt with Ferrum-Frontend 389b2af: its own words carry built-in Arabic and Hindi (61 words each, ui/src/locales, translated by the model and to be reviewed by native speakers), fetched for the page's language only. The labels it keeps in objects, its dialogs, its page titles and the words it keeps in variables go through t() as well, and the names and sizes it shows as they are keep their order right to left. Its pages are drawn once their words are in, and its entry carries only the parts of the kit it uses.

## 0.6.12

Rebuilt with Ferrum-Frontend 1f5981d: an action's link, code or token shown once is kept in a dialog to copy, and on a page that reads right to left, English left untranslated keeps its own order. Its own words go through the kit's t() (61 places), so a workspace's own words for its language reach them, and Admin, Interface words lists them under it (dist/words.json).

## 0.6.11

Rebuilt with Ferrum-Frontend 8a1c2e7: a workspace's own words for its interface (Admin, Interface words) reach its pages as they load; an attachment field that holds a picture shows it; and a value another record already has is said so, where the form said the record had been changed by someone else. Its own screens' margins, paddings, borders, alignment and insets go by the line's start and end, so they mirror right to left as the kit's do; what it places by coordinates (boards, timelines, charts, handles) stays as it was.

## 0.6.10

Rebuilt with Ferrum-Frontend 9d80f4f: right to left, its pages mirror as they read (icons that point along the line, margins and alignment by the line's start and end, arrow keys along it), and the records pages' words are in Arabic and Hindi.

## 0.6.9

Rebuilt with Ferrum-Frontend 204b713: a new record's box whose default is 1 shows ticked, as it is saved.

## 0.6.8

Rebuilt with Ferrum-Frontend 6cfda39: an action's dialog says every refusal, the errors on what the action made (another record's rows) among them, and an action with parameters and a confirmation asks once.

## 0.6.7

Rebuilt with Ferrum-Frontend b39fffb: its pages show times on a person's own clock when they chose one on their Account page, while today and due dates stay on the workspace's day.

## 0.6.6

Today's follow-ups, a deal's activity and the day at the top of Today are on the workspace's clock, naming its zone when the browser's is another. Rebuilt with Ferrum-Frontend d350579, so its records' pages show times on the workspace's clock too, a draft numbered on submit is headed as a draft, and a record of an app that is not installed says so.

## 0.6.5

Rebuilt with Ferrum-Frontend 20d08e5: a record page reads an empty number or check as the server does, so an action whose condition needs one shows, and a workspace's settings open as their one record.

## 0.6.4

Dates are the workspace's: a lead's qualified and converted days, an opportunity's close date, a quotation's expiry, an activity's day and today's exchange rate were UTC's, while reports run to the workspace's today. In the hours between the two midnights a deal won that day fell outside the day's report and its campaign's attribution, and the lead funnel left out the day's leads (found when Campaigns' suite ran just after midnight UTC for a New York workspace). The lead funnel's days and the attribution's end of the won day are the workspace's too. The suite runs in a zone whose date is not UTC's.

## 0.6.3

The actions ask for what they read: a quotation's Mark as Lost needs a lost reason and never asked for one, so it could not work from its page; an opportunity's needed the same; Convert to Customer could not be pointed at a customer who already exists. They now declare their lost reason and detail, and the existing customer and customer group.

## 0.6.2

A quotation's status says how it becomes an order: a submitted quotation offers Create Sales Order where ERP and the CRM and ERP connector are installed, and nothing said so where they are not. Rebuilt with Ferrum-Frontend 22d49b9: a settings page is headed by what it is.

## 0.6.1

Rebuilt with Ferrum-Frontend ae13c69: in a workflow state that names what may change, the other fields show read-only, and the fields the state needs show required.

## 0.6.0: email clicks as attribution touches

Where the Campaigns app and its CRM link (Campaigns' `campaigns_crm`) are installed, an email
campaign can belong to one of CRM's campaigns, and Campaign Attribution counts a click on it from the
address of a won deal's lead or contact, before the deal was won, as a touch of that campaign in the
order it happened. Opens are not touches: mail clients and their privacy proxies open mail by
themselves (FERRUM-CRM-002).

## 0.5.1

A draft quotation that breaks the product rules has an action, Add What the Rules Need: it adds each
item a line requires and the shortfall of one needed per unit, priced like any line, and says what it
added. Two items that exclude each other are left for a person to choose between.

## 0.5.0: campaign attribution and product rules

A Campaign Attribution report: the revenue of the deals won in a period, shared among the campaigns
that touched each one on its way (its lead's, its opportunity's and its submitted quotations', in
the order they were made) by a model you choose: Linear (equal parts, each campaign once), First
Touch or Last Touch. Deals no campaign touched are a line of their own, the shares add up to what
was won, and a sales user's report counts only the deals they may read (FERRUM-CRM-002).

Product Rules say what may be quoted together: an item that requires another on the same
quotation, two that exclude each other, or one that needs so many of another per unit (in stock
units). A draft quotation lists the rules its lines break as they change, and is not submitted until
none are. Sales managers keep the rules; sales users read them.

## 0.4.3

Personal-data requests find lead records by the person's phone number as well as their email, and list the lead records holding their name apart, for an administrator to judge (never erased for the name alone) (Ferrum's FERRUM-PRIVACY-002).

## 0.4.2

Rebuilt with Ferrum-Frontend daeadda: after an action runs, a record page shows what the action said it did rather than only that it is done.

## 0.4.1

Rebuilt with Ferrum-Frontend 89b7cc7: a field's label names its control for assistive technology, and a record whose title is a link shows that record's title, not its id.

## 0.4.0

- The pipeline is a board: drag a deal between stages, see what each is worth, drop it on Won or Lost. Touch
  screens and keyboards have the same moves from each card's menu. A move that is refused goes back, with the reason.
- A deal has a page of its own: where it stands, what is coming up, everything that happened, and a note, a call or
  a task logged without leaving it. Mail from Comms joins the story when Comms is installed.
- Today: what is due, in the order to work through it, with what asked to be followed up.
- Duplicate leads merge; a sales forecast by month; quotations past a limit need someone else's approval.

## 0.3.5

- The interface starts faster: its first download holds the frame and the app's own pages, and
  lists, forms, reports and other apps' screens load when first opened (Ferrum
  docs/plan/apps-ui.md §12.9). The build keeps it within the size budget.

## 0.3.4

- Record cards (the bar's previews on hover, Ferrum apps-ui.md U5) stay off the pipeline's board, whose rows
  already show what a card would.

## 0.3.3

- Rebuilt with Ferrum-Frontend db924b9: under the platform's bar the records frame no longer shows
  a second bell (the bar has notifications). CRM's own colours follow the theme's (borders, surfaces, the accent on hover).

## 0.3.1

- The launcher draws CRM with an icon (`contact`).

## 0.3.0

- CRM's own interface at /crm/ (Ferrum docs/plan/apps-ui.md §13, U4b), in `ui/` (built into
  `ui/dist` and embedded as `UI`): the pipeline on its home (open deals by sales stage with what
  they are worth and weigh, your open activities, new leads), and leads, deals, contacts,
  customers, quotations and activities in the records frame, CRM's modules in the sidebar.
- The launcher entry (Sales User, Sales Manager), New Lead and New Deal in the bar's Create menu,
  and its records, contacts and customers open in it (/open).

## 0.2.0

- CRM works on its own: it depends on the platform's `contacts`, `parties` and `products` instead
  of ERP's selling. Contacts and addresses moved to the platform's `contacts` package, with their
  hooks; CRM adds their lead and prospect links and the address rule.
- The connector app `crm-erp` (package `crm_erp`, shipped with CRM and offered where ERP is
  installed) brings what needs ERP: quotations' tax templates and taxes, "Create Sales Order", and
  the sales orders' link to their quotation. Requires the platform 0.3.2 (`column: true` overlays).
- Declares where it keeps people's personal data, so Administration → Personal data exports and
  erases it for a person (by email).
- Quotation lines can be in any of the item's units; orders made from them keep the unit, and an
  order line in another unit counts against the quoted quantity through stock units.

## 0.1.0

- First release as a standalone Ferrum app (previously part of the Ferrum repository).
