# Security policy

## Supported versions

Only the [latest release](https://github.com/ypothin/conky-studio/releases/latest)
receives security fixes. Please check that the problem is still there in it, or
on the `master` branch.

## Reporting a vulnerability

Please **do not open a public issue**. Report it privately instead, through
GitHub: [Report a vulnerability](https://github.com/ypothin/conky-studio/security/advisories/new)
(the **Security** tab, then **Report a vulnerability**).

Say what you found, how to reproduce it, and which version you use. You will
get an answer within a week, and the fix will be released as soon as it is
ready. Your report stays private until then, and you will be credited in the
release notes unless you prefer not to be.

## Scope

conky studio runs on your computer only, with your rights. A theme is a conky
configuration: once started, conky runs the commands it contains, as with
conky itself. Importing a theme runs nothing, and the commands it would run
are listed before you start it. These are worth reporting, for example:

- a theme that runs a command on import, or one that is not listed first;
- a file written outside the theme's folder on import or on export;
- any data sent over the network other than the weather request to
  [Open-Meteo](https://open-meteo.com).
