# Connections

CRM offers one connection, **Company details by domain** (below). A mailbox and a calendar at Gmail or Microsoft 365 are not CRM's
to connect: a person signs in to them in Mail, which keeps their mail as Communications and their events as calendar events, and CRM
files those on people by exact address and as meetings (src/filing.rs), whoever stored them.

# Company details by domain

CRM's one connection, **Company details by domain**, is turned off, on a placeholder address
(`https://provider.invalid/api`) with a bearer key (the secret `api_key`, which the workspace gives; CRM never reads it). Its one
operation, `lookup_company`, is a GET of `/companies` with the query `domain`, and `inputs: [domain]`: the platform refuses
any other input, so only a domain can leave. A workspace edits the description (Administration, Connections) for its
provider: the address, the path and query, and the pointers under `result`. The names on the left of `result`
(`name`, `industry`, `employees`, `annual_revenue`, `website`) are CRM's and stay; what they point at is the provider's.

What CRM reads from the answer: `name` (a lead's organization), `industry` (kept only if it is one of the field's options,
in any case), `employees` (a whole number, put into the field's own size range), `annual_revenue` (a decimal from 0 to
10^15), `website` (begins with http or https). Texts over 140 characters or with control characters are dropped, and so is
anything else the provider sends. Only fields that are empty on the record are filled.

Turn on **Look Up Company Details by Domain** in CRM Settings, then press **Fill In Company Details** on a lead or a
prospect. No provider ships and none was tried: the test (`tests/tier1_it.rs`, `company_details`) runs this against the
platform's test connection, which answers from the fixture written beside each operation.
