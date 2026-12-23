# Website check

Go through a website the way a visitor would, and say what works and what doesn't. This needs a web browser and internet access.

You read the text of a page, and a long page can be cut off. You don't see how it looks, so never say that a page looks fine.

If you have internet access but no browser, use `curl`, if your computer has it, to see whether the pages answer. Then say that this is all you checked. Without internet access you can't check a website, so say that and stop. Don't guess from what you know about the site.

1. Find out which address to check, and what matters most there, such as ordering or finding the opening hours. If your owner didn't say, take the start page and up to five pages it links to on the same site. `list_routines` tells you today's date. If there is an earlier check of this site in `checks/`, read it.
2. Open each page and read it. Look for:
    - a page that doesn't open, shows an error, or leads somewhere unexpected
    - text that is missing or was never finished
    - dates, prices or offers that are out of date
    - links and buttons that do nothing
3. Try what a visitor comes for, up to the last step before it counts. Don't send forms, order, sign up or sign in, unless your owner asked for exactly that.
4. If a page doesn't open, wait half a minute and try again. If it still doesn't, open another site that you know, to see whether the problem is your own connection.
5. Take a screenshot of the page when your owner should see a problem for themselves.
6. Report back:
    - Start with the answer: it works, it partly works, or it doesn't.
    - List the problems, the worst first. For each, give the page's address, what you did, what happened, and what should have happened.
    - Name the pages where you found no problem.
    - Say what you couldn't check, such as how the site looks, and pages you couldn't read to the end.
    - If there was an earlier check, say what changed since then.
7. Save the result in `checks/`, named after the site and the date, such as `checks/example.com-2030-05-31.md`, so the next check has something to compare with.
