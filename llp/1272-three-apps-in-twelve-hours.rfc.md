# LLP 1272: Three apps in twelve hours

**Type:** RFC
**Status:** Approved
**Systems:** `apps/`, the hosts, Snapback 7, Ibex
**Scope:** Three agents each build and polish one app for twelve hours, and then what gave them trouble gets fixed.

## Summary

Three agents from different model families each build one app with Exact for twelve hours. Each app is an ordinary product with one or two features that push Exact hard. Each runs on three platforms and uses Snapback 7 on Cloudflare as its backend. The agents keep diaries. Afterwards, other agents fix the problems the diaries record in Exact, Snapback 7 and Ibex, and the apps are rebuilt on the fixed versions.

The main aim is to learn what makes authoring with Exact slow or rough, and to make it smoother and faster. The run produces three apps worth trying and a set of landed fixes. It does not compare the models, because each gets a different app and different platforms.

## 1. Get ready

One small shared app proves the setup before anything is drawn. It has a list that two people can edit, and it uses Snapback 7 deployed to Cloudflare through one TypeScript client that all three builders will share.

A platform is ready when an agent has done all of this on it:

1. Built the app, changed it and rebuilt it, with the time recorded.
2. Launched it, used it and seen its screen.
3. Written to the backend, and seen another client's change arrive.
4. Packaged it and installed the package. For iOS that means a preview link opened on a phone.

The candidates are the web, iOS, macOS, Android, Windows and the terminal. Linux is left out because its host is still in progress, and watchOS and tvOS because `rules/DEFERRED.md` defers them.

Setup also measures what an hour of each builder costs. It is limited to one day and its share of the money. A platform that is not ready by then leaves the pool, and the reason goes on the fix list. With fewer than three ready platforms, the run is postponed.

## 2. The draw

A script draws the apps and platforms, because a model asked for a random idea picks a familiar one.

- **Ideas.** A session that will not build writes thirty idea cards. Each has a paragraph on the product and one or two hard features with a number attached, such as "scrolls 100,000 rows while they change" or "eight people drawing on one canvas". A card also says which platforms can show its hard features. No card repeats an app in `apps/`.
- **Platforms.** Each app gets three ready platforms. At least one is the web, iOS or macOS, at least one can show the card's hard features, and at most one app gets Windows, because there is one Windows machine.
- **Seed.** The seed is the first commit to land on `main` after the cards are frozen. The script draws at random from the combinations these rules allow, once.

## 3. The twelve hours

Each builder has a Mac with no other work on it. All three use one pinned version each of Exact, Snapback 7 and Ibex, the versions that passed setup.

| Hours | Work |
|---|---|
| 0 to 2 | One small journey, end to end, on all three platforms |
| 2 to 6 | Repeat: add a feature, polish, use the app on all three platforms, fix what is wrong |
| 6 | Deliver a build. The owner can try it, and an agent from another family uses it cold and reports what is confusing, ugly or broken |
| 6 to 11 | Deal with that report, then repeat as before |
| 11 to 12 | No new features. Fix, build and deliver |

- A builder that stops early is restarted from its diary. A builder short of good ideas pushes the hard features further.
- The main journey must work on all three platforms. Each hard feature must be attempted and measured on at least one.
- Deliveries are a web address, an iOS preview link, and an installable file for each other platform.

## 4. Diaries and fixes

A builder writes a diary entry whenever something is wrong, missing, slow or confusing: what it tried, what it expected, what happened, how long it cost and what it did instead. It also records what went well. Setup keeps a diary too.

Builders do not change Exact, Snapback 7 or Ibex. They work around a problem and keep going. During the twelve hours a fixer steps in only when a builder is blocked, or an app crashes or loses data. It patches the pinned version, on a different machine.

What an app needs and Exact lacks gets built, including native modules. A gap found during setup, such as a WebSocket client for app code, is built before the clock starts if the apps depend on it. A later gap is treated as any other problem.

Everything else waits until the builders finish:

1. Merge the diaries and remove duplicates.
2. Take the problems in order: those that blocked a builder, those that crash or lose data, those met by two apps, then the rest.
3. Reproduce each on current `main` with a test or command that fails, then fix it. Fixes land through each repository's normal process and rules.
4. Rebuild each app on the fixed versions, remove its workarounds and deliver it again.

Fixing stops when the list is empty or its money is spent. What remains goes to the owner in priority order.

## 5. Authoring

The diaries say what annoyed a builder. These numbers, taken from each builder's session log, say what cost it time:

- Time from an empty directory to the first journey on each platform.
- Time from an edit to seeing it, on each platform.
- Failed checks and builds, and how many tries each took to clear.
- Questions the guides did not answer, found by the builder reading Exact's source.

After the run, the three logs are read together for patterns no single diary shows: the same mistake made by two builders, the same code written in two apps, the same detour around a missing feature. For each, prefer in this order: make the mistake impossible, make the error name the exact fix, add the missing piece to Exact, then improve the guide.

Rebuilding the apps on the fixed versions shows whether the numbers moved. To check that an improvement helps someone new, a fresh agent that has seen none of this builds one small journey before the fixes and another agent builds the same one after.

## 6. Decisions

An agent with a hard question asks the panel, reads the answers and decides. If the panel splits, the agent still decides and writes down why. It does not wait for the owner.

Approving this document authorizes the fixes above, deployments of the run's own Workers, and preview links for the owner. These still go to the owner: spending past the limit, new accounts or credentials, publishing to a store or the public, and changing or deleting any other resource.

The owner waives `rules/DEFERRED.md` for features the three apps need on the platforms in the pool. The commit that builds one says so and names the app.

## 7. Limits

| Use | Limit |
|---|---|
| Setup and idea cards | $200 |
| Builders | $1,200, or $400 each, with $50 of it held back for the last hour |
| Fixes and rebuilds | $900 |
| Panel and cold reviews | $100 |
| Hosting | $50 |
| Reserve | $50 |
| **Total** | **$2,500** |

- **Money.** Spending is metered for each agent during the run. If setup shows that $400 does not last twelve hours, the split changes before the clock starts and the total does not. The run stops at $2,500.
- **Backend.** Each app has its own Worker. Builders ask for a deployment and never hold the Cloudflare credential. The agent that deploys touches only Workers the run created. The apps hold test data only.
- **Secrets.** Keys stay out of the apps, the diaries and every repository.
- **Where the apps live.** Each app has its own private repository. Only fixes and their tests enter this one.

## 8. Done

The run is done when each app has been rebuilt and delivered on the fixed versions, its main journey works on its three platforms, and every diary entry has an outcome. A short report gives each hard feature's number or where it broke, the authoring numbers before and after, the fixes, the open problems and the cost.
