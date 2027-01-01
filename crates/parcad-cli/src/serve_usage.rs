//! What `parcad serve --help` prints.

const SERVE_USAGE: &str = "usage: parcad serve [--port N] [--bind ADDR]\n\
       parcad serve --hosted --tokens FILE --tenants-dir DIR --public-host NAME [--bind ADDR] [--port N]\n\
\n\
  --port N           the port, 4242 or PARCAD_HTTP_PORT\n\
  --bind ADDR        the address, 127.0.0.1; anything else needs --hosted\n\
  --hosted           one server for many accounts, each behind a bearer token: no UI, no editor\n\
  --tokens FILE      the tokens file; `parcad token new <tenant-id> --tokens FILE` adds a line\n\
  --tenants-dir DIR  where each account's parts live, DIR/<tenant-id>\n\
  --public-host NAME where clients reach the server, behind whatever terminates TLS: cad.example.com\n\
                     is https://cad.example.com; http://127.0.0.1:4398 for a plain-HTTP host under test\n\
  --link-lifetime N  seconds a reply's url fetches its file with no bearer, 86400 (24 h)\n\
  --link-secret FILE what signs those urls: 32 random bytes, made on the first start; the tokens\n\
                     file's name plus .secret unless given. A new secret ends every link handed out\n\
  --builds N         builds in flight at once across every account, the machine's cores by default\n\
  --limit NAME=N     move one per-account limit (N, or off); PARCAD_LIMIT_<NAME> in the environment\n\
                     too, which a flag overrides. Each, with its hosted default:\n\
{limits}\n\
  --edge-key FILE     the Ed25519 public key of an edge in front of the server (an OAuth front):\n\
                     a pass it signs opens the account it names, with no token here\n\
  --edge-origin NAME the host the edge forwards to, which its passes are addressed to\n\
  --revoked FILE     account ids to refuse however they arrive, one a line; ends their links too\n\
  --service-accounts FILE  account ids that are nobody's use of the server (yours, a test's, a\n\
                     reviewer's), one a line, or their beginning and *: left out of every count\n\
  --window URL       the page where an account's user opens and edits their parts, signed in\n\
                     (ParCAD web, https://parcad.dev/app): a model is told it, so it can say where\n\
  --shared-at URL    let an account share a part by link: the address its page is reached at, ending\n\
                     in /p (https://parcad.dev/p). The server answers /p/… to anyone. Without it no\n\
                     part can be shared. `parcad shared` lists the links and takes one down\n\
  --list-without-sign-in  with --edge-key: answer initialize, tools/list and the other listings of\n\
                     /mcp with no bearer, so a directory or an agent sees the tools; every call\n\
                     still signs in. Off by default: a client that signs in only when initialize\n\
                     is refused never signs in with it on (docs/HOSTING.md)\n\
  --guests DIR       with --edge-key: a person with no account makes a first part, kept there for a\n\
                     day, and signs in for the file; a folder beside --tenants-dir, on its disk\n\
  --stats-dir DIR    keep counts there, with no account id: daily totals of calls, builds and\n\
                     failures (`parcad stats DIR`), and how the people who sign up get on\n\
                     (`parcad people DIR`)\n\
  PARCAD_BUCKET      in the environment: keep every account in an S3 bucket too, so that this disk can\n\
                     be lost (docs/HOSTING.md, \"Parts in storage\"; `parcad bucket --help`)\n\
  --worker-memory-mb N  the memory each kernel worker may allocate (Linux enforces it), or off;\n\
                     PARCAD_WORKER_MEMORY_MB. By default the container's memory, less 1 GB for the\n\
                     host, shared among --builds";

pub(crate) fn text() -> String {
    SERVE_USAGE.replace("{limits}", &parcad_host::limits::help(&parcad_host::limits::Limits::hosted()))
}
