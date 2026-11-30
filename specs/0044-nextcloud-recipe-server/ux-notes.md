# UX notes

One page, "Recipe server", in the household navigation, in the order a person needs it:
1. **Share a recipe** – reached from "Share on recipe server" on a recipe. Shows the recipe as
   it will be sent, then one checkbox with the dedication in plain words and one button. The
   button stays disabled until the box is ticked. Without a token the page says who has to
   store it instead of offering a dead button.
2. **Our uploads** – newest first, one status word per upload, the moderator's reason in full,
   and the rule report's open points on request.
3. **Moderation** (owner) – what waits, oldest first; one upload opens below the list with the
   content, how the rules read each line, open points, then name, reason and three decisions.
   Reject and return stay disabled until a reason is written; accept is the primary action.
4. **Connection** (owner) – two password fields that say "stored" or "not stored"; values are
   never filled back in.

Texts are keyed in English and German. Messages of the rule report come from the service in
English and are marked as such. The decision and the dedication say that they are final.
States are words, not colour alone. Keyboard and screen-reader use, 390 px width and dark
theme follow the existing pages; the page was checked with axe (WCAG 2.2 AA rules).
