# Security

Found a way to get at somebody else's parts or account, to run code where a part's
script should not, or anything else that puts people at risk? Write to
**contact@parcad.dev** or [report it privately on GitHub](https://github.com/ierehon1905/parcad/security/advisories/new),
in English or Russian. Please do not open a public issue for it.

## What is covered

- The hosted ParCAD at `mcp.parcad.dev`: sign-in, accounts, and the parts kept or
  shared by link there.
- The apps: the desktop app, the `parcad` command, and ParCAD web at
  `parcad.dev/app/` with the relay it connects an AI through.
- The site, `parcad.dev`, and the packages and plugins published from this repository.

A part that comes out wrong is a bug and no secret:
[open an issue](https://github.com/ierehon1905/parcad/issues).

## Which versions get fixes

The newest release. The hosted ParCAD and the site run it. Update an installed app
before you report, in case the problem is gone.

## What to send

- What an attacker could do with it.
- The steps to repeat it: the version, the system, and the script or request.
- Whether anybody else knows.

Try it on a ParCAD of your own (`parcad serve` on your machine). The
[terms](https://mcp.parcad.dev/terms) of the hosted one do not allow probing it or
getting around its limits. If you came across other people's data, stop there, keep
no copy, and say so in the report.

## What to leave out of a public issue

If you are unsure whether something is a security problem, treat it as one and report
it privately. Never put these in an issue, a pull request or a discussion:

- the steps or the code that use the problem;
- tokens, sign-in codes, signed export links, or the link that connects an AI to your tab;
- other people's addresses, accounts or parts.

## What to expect

One person, Leon Minasian, reads the reports. He answers as soon as he can, and tells
you whether he could repeat the problem and when the fix is released. There are no
fixed hours and no bounty.

Please keep the problem to yourself until the fix is out. If you want to publish
something about it, write first and agree on a date.
