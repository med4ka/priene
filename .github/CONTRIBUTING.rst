Contributing to Priene
======================

You can help by checking a folder in your agent, adding a JSON profile,
improving an example or fixing a bug. Start with the smallest change
someone else can reproduce. English and Indonesian reports are welcome.

Try the migration demo
----------------------

Run ``priene demo`` with the 0.2.0 candidate. From a checkout with Rust,
use ``cargo run --locked -- demo``. It creates a temporary project and
removes it after comparing the sample packages. You can run it without
installing an agent or signing in.

Which skill would you keep as it is? Which copy would you inspect first?
If a line is unclear, send
`feedback about the demo <https://github.com/med4ka/priene/issues/new?template=preview-feedback.yml>`_.
Use only the sample names. No screenshots or terminal dumps are needed.

Check an agent without writing Rust
-----------------------------------

1. Use an empty project and a client you already have. Find its documented
   project skill folder. For example, Cline uses ``.cline/skills``.
2. Create a folder named ``priene-sample`` under that folder.
   Save the following text in ``priene-sample/SKILL.md``.

   .. code-block:: text

      ---
      name: priene-sample
      description: Check a disposable skill in a local project.
      ---

      Reply with the words "Sample loaded" when explicitly invoked.

3. Reopen the project and check the client's skill list. Seeing a name in
   the list is enough for a discovery report. No model call is required.
4. `Report the result <https://github.com/med4ka/priene/issues/new?template=agent-profile.yml>`_.
   Include the client version, OS, relative folder and what you saw.
   Say whether you checked files, the client's list or an actual invocation.

Use synthetic data. Keep home paths, real manifests, private project names,
backups, tokens and raw diagnostic dumps out of public reports.

Add a profile
-------------

Fork the repository and create a branch from ``main``. Copy
``examples/agent-profile.json`` to ``profiles/<client-id>.json``.
The template uses a fictional editor that identifies a skill by its folder.
For a client that uses the manifest name, start with ``profiles/kiro.json``.
Replace the example ID, roots and identity rule with documented values.
Users opt in by passing the profile path to the CLI.

* Use ``schema_version`` 1. Set ``name`` to the file stem, using 1 to 64
  lowercase ASCII letters, digits and single hyphens between words.
  Built-in names and ``custom`` are reserved.
* List project-relative roots in ``project`` and home-relative roots in
  ``user``. Either list may be omitted. Use 1 to 16 roots in total.
  Give each root as a relative path of at most 240 UTF-8 bytes with forward
  slashes. The root contains packages, each with its own ``SKILL.md``.
* Exclude absolute paths, parent segments, variables, globs, links, reserved
  filesystem names and overlapping paths in the same scope. Profiles contain
  no commands. Keep the JSON object within 16 KiB.
* Use ``"identity": "name"`` for the frontmatter name (the default) or
  ``"identity": "folder"`` if the client uses the containing folder as its ID.
* Add a row to the client table under "Inspect another agent" in the README.
  Link the profile with ``[profile](profiles/<client-id>.json)`` so readers
  can open the exact file that the CLI and CI check.
  Link the official documentation and describe any setting or client-specific
  rule the profile cannot capture. Separate documented behavior from your test.

The profile tests pick up every JSON file in ``profiles/``. For each root,
they put a sample folder and a differently named manifest in an isolated
workspace. They check which ID appears and which locations remain visible
outside the project. A passing test confirms Priene follows the profile.
Report separately what you observed in the actual client.

The CLI on ``main`` supports profile files. With Rust 1.85 or newer,
run these checks from the checkout using your own profile and workspace.

.. code-block:: sh

   cargo test --locked --test profiles
   cargo run --locked -- explain priene-sample --profile profiles/kiro.json --cwd ../sample-project

Check that the expected project path appears. Repeat from an unrelated empty
project with no matching personal skill. A clean missing result exits with 1.
If your client shares a folder with another agent, try a comparison too.
For instance, Junie and Codex can see the same project skill under
``.agents/skills``. From the repository checkout, run

.. code-block:: sh

   cargo run --locked -- compare --from-profile profiles/junie.json --to codex --cwd ../sample-project

Expect ``shared`` for the same package directory. A skill found only in
``.junie/skills`` with no corresponding Codex entry should be ``source_only``.
Use separate sample names to avoid introducing an unrelated conflict.

If you cannot run Rust locally, describe the client check and let CI run the
automated tests on your pull request.

Submit a change
---------------

Open a pull request against ``main`` from your fork. Link the relevant issue
if there is one, explain what changes for the user and list the checks you
actually ran. A focused documentation change is welcome on its own.

For a profile submission, include these three lines in the pull request body.

.. code-block:: text

   Client and version, operating system
   Official skill location documentation and any trust or scope settings
   Synthetic sample result in the project and outside it, or checks still needed

For Rust changes, add a regression test with disposable folders. Keep commands
read-only by default. Never execute scripts from a scanned package. Run the
following checks before submission when available.

.. code-block:: sh

   cargo fmt --check
   cargo clippy --all-targets --all-features --locked -- -D warnings
   cargo test --all-targets --locked

See the `README <https://github.com/med4ka/priene#verify-a-release-candidate>`_
for packaging checks. Browse
`good first issues <https://github.com/med4ka/priene/labels/good%20first%20issue>`_
to find a starting point.
