# The Replacement of Descriptive Notation by Algebraic Notation in Chess

A case study in how a competing notation system — invented earlier than its rival, used continuously in some chess cultures for over 130 years, and demonstrably more compact and unambiguous — nonetheless took roughly two and a half centuries to displace its rival in the English-speaking world, and required a top-down ruling by an international federation to seal the change.

---

## The Competing Systems (with concrete examples)

The same opening move — White's king pawn advancing two squares — has been recorded in many different ways:

- **Descriptive (English):** `P-K4` ("Pawn to King's Fourth"). Each square has two names, depending on whose side you read it from; Black's reply `P-K4` refers to a different square (e5 vs. e4 in absolute terms).
- **Algebraic (short / standard):** `e4`. Files are lettered a–h from White's left; ranks numbered 1–8 from White's side. Every square has one name.
- **Long algebraic:** `e2-e4`. Both source and destination given.
- **Figurine algebraic:** Replaces the piece letter with a Unicode-style piece icon (♘c6 instead of Nc6) so that publications work across language boundaries.
- **ICCF numeric:** `5254`. Files and ranks are both numbered; entirely language-independent. Devised by Wildt of Göttingen c. 1803 and adopted by the International Correspondence Chess Federation as its official system because correspondence games crossed language and alphabet barriers.
- **Smith notation:** A reversible coordinate notation (source square, destination square, captured-piece code) used by some engines and tools because it can be inverted to "take back" a move; awkward for humans.
- **Universal Chess Interface (UCI) long algebraic:** `e2e4`, `e1g1` (castling), `e7e8q` (promotion) — the de facto wire format between modern engines and GUIs.

The decisive contrast that determined the historical outcome was between descriptive and algebraic. Consider one Evergreen Game move recorded both ways:

- Descriptive: `N-KB3 N-QB3` (move 2)
- Algebraic: `Nf3 Nc6`

The descriptive version reads aloud naturally ("knight to king bishop three") but encodes the rank from each player's own perspective; the algebraic version is shorter and the same string identifies the same square no matter who is looking.

---

## Early History of Algebraic (Stamma Onward)

A near-modern coordinate notation was published, of all places, in London in 1737. **Philipp Stamma**, a Syrian player from Aleppo who had settled in England, brought out *Essai sur le jeu des échecs* in Paris that year (an enlarged English edition followed in 1745 as *The Noble Game of Chess*). Stamma's system already had a1–h8 squares and numbered ranks; the main residual differences from modern algebraic are that he used `p` for any pawn move and the file letter (A–H) of a piece rather than a piece-initial like N or B.

Stamma's notation did not catch on at first, and the immediate reason is not pedagogical or technical but personal: in 1747, in London, Stamma was crushingly defeated in a match by **François-André Danican Philidor**. Philidor's *L'Analyse du jeu des Échecs* (1749), the most influential chess book of the next century, used a verbose literal/descriptive style. As Wikipedia's *Descriptive notation* article puts it, this rivalry "may have led to the adoption of a descriptive system for writing chess moves, rather than Stamma's coordinate-based approach" in English. So the early-modern Anglosphere standardized on the loser's notation because the winner had used it.

(There are even earlier oddities: H. J. R. Murray's *A History of Chess* notes a 12th-century French manuscript, "MS. Paris Fr. 1173," already used letters a–h for the files, with ranks lettered in reverse. These antecedents were forgotten.)

Algebraic notation was rehabilitated on the Continent in the early 19th century. Moses Hirschel introduced piece-initial letters in the 1780s; Johann Allgaier with Aaron Alexandre developed modern castling notation in the 1810s. The decisive book was the **Handbuch des Schachspiels** (1843), begun by Paul Rudolf von Bilguer and completed after his death by Tassilo von Heydebrand und der Lasa. The *Handbuch* combined tabular opening analysis with algebraic notation; it was the central reference work of 19th-century German chess and effectively standardized algebraic for the German-speaking world. Howard Staunton, writing *The Chess-Player's Handbook* in 1847, *described* algebraic notation in the back of his book and credited the idea to "Alexandre, Jaenisch and the Handbuch [des Schachspiels]" — but he wrote the body of his own book in descriptive ("P. to K's 4th."), and his book became the English-language standard.

---

## Why Descriptive Dominated the Anglosphere

Descriptive notation in something close to its modern form crystallized in 19th-century English chess writing (with cognate systems in Spanish and French, e.g. Spanish `P4R` for `P-K4`). It had three apparent virtues that defenders cited for over a century:

1. **It mapped onto natural language.** "Pawn to King Four" sounded like English; "e4" sounded like a coordinate from a navy gun chart.
2. **It preserved symmetry between the two sides.** A maxim such as "develop your knight to KB3 early" applied equally well whether you were playing White or Black; in algebraic, the same advice has to be expressed as "Nf3 if White, Nf6 if Black." Edward Winter's contributor W. H. Cozens gave a memorable example in *Chess Notes*: "What is the longest gap in master play between P-Kt3 and the subsequent B-Kt2?" becomes, in algebraic, the leaden "between the playing of b3, b6, g3 or g6 and the subsequent Bb2, Bb7, Bg2 or Bg7, as the case may be." Cozens concluded that "Algebraic, for some purposes, can be downright silly."
3. **Captures showed *what* was captured.** `BxN` told you a knight was lost; algebraic's `Bxc6` only tells you the square. Defenders argued that descriptive made it easier to track material visually when skimming a game.

These were genuine advantages, not just confabulated rationalizations. The Wikipedia article on descriptive notation still lists them today. Together with the inertia of a vast existing literature — every Alekhine, Tarrasch, Nimzowitsch, and Capablanca English-language collection was in descriptive — they kept the system entrenched.

There was also outright cultural antagonism. In February 1915, in the depths of the First World War, the *Chess Amateur* editorialized: "We consider the English method perfectly satisfactory and by far the best that has ever been devised. … The only rival notation is the German method, which for stupidity and clumsiness would be difficult to beat." A few months earlier the same magazine had announced it would "clear our pages of every vestige of the German Notation." Algebraic notation was rebranded as enemy notation, and that rebranding stuck for at least a generation.

---

## The Continental / Anglo Divide

By roughly 1850, then, the chess world had bifurcated:

- **Continental Europe** (Germany, Austria, Italy, Holland, later Russia and the USSR) used algebraic, standardized via the *Handbuch*. The *Chess Amateur* itself acknowledged in November 1907 that "Should the happy time come when chessplayers throughout the world agree to adopt one system of notation, that system will be the one which originated in Germany."
- **The Anglosphere and the Latin world** (Britain, the United States, Canada, Australia, plus Spain and France with their own descriptive variants) used descriptive.

The split lasted, essentially unchanged, until the 1970s. Edward Lasker tried to publish *Chess and Checkers: The Way to Mastership* (New York, 1918) in algebraic notation and was attacked in the *American Chess Bulletin* by a reader who deplored this "mania for improving the established chess notation by freak innovations." H. F. L. Meyer's *A Complete Guide to the Game of Chess* (London, 1882) — one of the very few 19th-century English chess books in algebraic — went so far as to rename the pieces King, Lady Queen, Monument, Neighbor, Over-leaper and Pawn (so that K, L, M, N, O, P would parallel the file letters A–H); it sank without trace.

Even *within* descriptive there were unresolved sub-disputes that consumed magazine pages. The most famous: should the knight be `Kt` (the visible old standard), `N` (phonetic), or `S` (from German *Springer*, used by problemists)? Bruce Pandolfini's predecessors fought about this for decades. C. J. S. Purdy in *BCM* (August 1934) lobbied for `N`. The *Australasian Chess Review* switched from `Kt` to `N` in the mid-1930s, *Chess Review* about a decade later, *CHESS* in the 1950s, and the *BCM* not until the 1970s. Even an apparently trivial sub-question of notation took 40+ years to converge.

---

## FIDE's 1981 Standardization

The decisive top-down event was FIDE's ruling that algebraic notation alone would be recognized for purposes of dispute resolution and official scoresheets. FIDE adopted algebraic as its sole official notation in 1981. The current FIDE Laws of Chess (Appendix C) still state that "FIDE recognises for its own tournaments and matches only one system of notation, the Algebraic System."

The motives behind the FIDE ruling were transparent:

1. **International standardization.** FIDE adjudicated disputes across countries with different descriptive variants (and Cyrillic, Greek, Hebrew, Arabic, etc. piece initials); an arbiter could not be expected to translate between four flavors of `P-K4` and `1.e4` when ruling on a scoresheet.
2. **Computer compatibility.** By 1981 chess databases were viable. *Chess Informant* had been publishing semi-machine-readable annotated games since 1966; *ChessBase* would launch in 1986. None of this worked in descriptive.
3. **The figurine algebraic precedent.** Chess Informant (Šahovski Informator), founded in Belgrade in 1966 by Aleksandar Matanović and Milivoje Molerović, had pioneered **figurine algebraic notation** — algebraic moves with the piece letter replaced by a small piece icon — precisely so that one printed volume of annotated grandmaster games could be sold globally without translation. By 1981 every serious tournament-going player who consulted *Informant* (and its sister *Encyclopaedia of Chess Openings*, from 1974 on) was already fluent in figurine algebraic. FIDE was ratifying a fait accompli among elite players, not imposing a novel scheme.

---

## The Role of Computers & Databases

Computer chess put a finger on the scale that descriptive could never compete with. The defining technical problem of any chess database is *uniqueness*: every move must be encodable as one and only one string. Descriptive notation cannot satisfy this without elaborate disambiguation, because each square has two names; even Chernev, a defender of the old notation, recommended writing `9 QxP(B6)ch` when `9 QxPch` was technically sufficient, because readers couldn't otherwise locate the pawn. Edward Winter cites a real case from *The Book of Chess Lists*: `36 QN-K5` is ambiguous because each player may count the squares from his own perspective, and `Bird vs. Mason, New York 1876` shows it going wrong in print.

The internal lingua franca of chess software is now **UCI long algebraic** (`e2e4`, `e7e8q`) for engine-GUI communication, and **PGN (Portable Game Notation)** — wrapping short-form algebraic in a small tagged header — as the universal human/machine interchange format. Both are direct descendants of the algebraic family; neither has any descriptive analogue. Once *ChessBase*-style databases became the standard professional working tool in the late 1980s and 1990s, the prior literature in descriptive became literally untranslatable without manual re-keying, and that economic fact accelerated the conversion of every classic book to algebraic editions.

---

## The Actual Transition Timeline

Despite the 1981 FIDE ruling, the transition in the English-language popular literature began earlier and finished later than the headline date suggests:

- **1966:** *Chess Informant* launched in Belgrade with figurine algebraic. By the mid-1970s, every aspiring tournament player on either side of the Iron Curtain owned *Informants*.
- **November 1972:** *Chess Life* editor Burt Hochberg announced that despite only 18% of USCF members favoring algebraic, the USCF Policy Board would begin a transition; the magazine briefly printed games in three notations (descriptive, short algebraic, long algebraic) so readers could acclimate.
- **Mid-to-late 1970s:** Younger American and British players adopted algebraic; older ones resisted. Batsford (the dominant British chess publisher) began publishing new books in algebraic; *BCM* converted to figurine algebraic in the 1970s.
- **1980:** Wikipedia's *Algebraic notation* article gives this as the rough date when algebraic became prevalent in English-language publications.
- **1981:** FIDE stops recognizing descriptive for dispute resolution.
- **1980s:** Batsford and other publishers begin systematically re-issuing "algebraic editions" of classic books (Alekhine, Capablanca, Tal, Petrosian, Reti). Edward Winter's 1997 essay *Capablanca Goes Algebraic* dryly observes: "Chess books in the descriptive notation are becoming unmarketable, rather like black and white films."
- **1990:** *Modern Chess Openings* — the canonical English-language opening reference since 1911 — finally switches to algebraic with MCO-13 (Walter Korn / Nick de Firmian). It had used descriptive for twelve editions across 79 years.
- **Early 2000s:** Columnists Larry Evans and Andy Soltis at *Chess Life* — the last visible institutional holdouts — finally drop descriptive under editor Peter Kurzdorfer.
- **March 2021:** A *Chess Life* essay titled "In Praise of Descriptive Notation" makes the nostalgia explicit; the notation is dead enough to be praised.

The transition therefore took roughly half a century from the first serious challenge (*Informant* 1966) to the final newspaper-column holdouts (early 2000s). Counting from FIDE's 1981 decree, it still took 20+ years to flush descriptive out of the most visible English-language chess venues — and FIDE's decree itself only ratified what tournament players were already doing.

---

## Holdouts & Counterarguments

The defenders were not crackpots. They had three substantive points, all conceded by careful observers:

1. **Symmetry / aphorisms.** "A pawn on the seventh is worth two on the fifth" works in descriptive for either color; in algebraic it has to be split into a White and a Black version. Many traditional chess maxims live more naturally in descriptive ("Once get a knight firmly posted at K5 and you can go to sleep" — Anderssen). When David Levy and Kevin O'Connell quoted this in algebraic in *Instant Chess* (1984) it produced the absurdity "a knight firmly posted at e6 (White) or e3 (as Black)" — exactly the deformation Cozens had warned about.

2. **Legibility of handwriting.** *Chess Notes* correspondent Gordon Pollard observed that descriptive scoresheets, even when scrawled in time-trouble, could usually be reconstructed; algebraic scoresheets, with their thicket of c/e and h/b confusions, sometimes could not. (This advantage evaporates entirely when scoresheets are typed or input directly into databases.)

3. **Tracking material.** Descriptive's `BxN` tells you immediately that a knight has been lost; algebraic's `Bxc6` requires you to remember what was on c6. Wikipedia's *Descriptive notation* article still lists this as a genuine advantage.

There are also still narrow contexts where descriptive-style language survives. Chess pedagogy aimed at absolute beginners often retains "fianchetto your bishop to the long diagonal" rather than "Bg2"; tactical-pattern instruction frequently identifies squares relative to the player ("a knight on the sixth rank near the king"). And the maxim-quoting habit means that *anyone* writing about classical games will still produce sentences like "Black's pawn structure on the king's wing was shattered" — a descriptive thought, not an algebraic one.

But algebraic won, and the technical case was overwhelming once chess crossed two thresholds:

- **Internationalization.** Once any non-English-speaking player needed to read your annotations, descriptive's `KKt2` became gibberish; figurine algebraic was self-explanatory.
- **Mechanization.** Once any machine needed to read your moves, descriptive's per-player coordinate system became a parser's nightmare. There is no good reason to design Smith notation, UCI, or PGN around `R(QR3)-Q3` rather than `Ra3-d3`.

---

## Scholarly Disagreements & Surprises

Chess history scholarship is largely amateur — there is no PhD program in chess historiography — and Edward Winter is the closest the field has to a recognized arbiter. With that caveat, several findings cut against the obvious narrative.

**Surprise 1: Algebraic came first.** Stamma's 1737 book preceded the formalization of descriptive by a century. The standard story that descriptive was the "original" English notation and algebraic the "modern" replacement is backward; descriptive was the formalization that displaced an earlier (if rough) algebraic.

**Surprise 2: The 1747 match. ** A single match — Philidor's defeat of Stamma in London in 1747 — plausibly steered two centuries of Anglosphere chess literature onto the inferior notation. There is no comparable inflection in the German tradition, which followed the *Handbuch* (1843) without similar drama.

**Surprise 3: The pro-algebraic case took >100 years to win in English even though the same English-language scholars who used descriptive had already published *descriptions* of algebraic in their own books.** Staunton (1847) explained algebraic in his appendix, credited German authors with it, and proceeded to use descriptive for 600 pages. The information was not hidden; it was rejected.

**Surprise 4: USCF members opposed the change 4-to-1 at the moment USCF began making it.** Hochberg's 1972 *Chess Life* announcement reported only 18% support for algebraic. The Policy Board went ahead anyway — a top-down imposition. The change was *not* a democratic groundswell; it was elite tournament practice (driven by *Informant*) being forced through the popular-literature pipe over reader objection.

**Surprise 5: Cognitive/pedagogical evidence is thin.** No serious empirical study compares learning speed for the two notations. Claims that "algebraic is easier for beginners" are largely advocacy. Pollard's testimony in *Chess Notes* — that players who learned descriptive first habitually misnumbered ranks in algebraic when playing Black — is an unsystematic but plausible counter-observation. It is entirely possible that descriptive's defenders were partly right on cognitive grounds and lost anyway because internationalization and computers had already settled the question.

**Surprise 6: FIDE's role was ratifying, not initiating.** By the time of the 1981 ruling, every world-championship-level player already used algebraic in *Informant* analyses. FIDE did not push the change; it certified that the change had effectively happened among elite users and was now binding on arbiters.

**Surprise 7: The "old books" problem became a forcing function.** As Winter chronicles in *Capablanca Goes Algebraic*, by the 1990s major chess publishers were systematically reissuing classic books in algebraic — sometimes well (Nunn's 1996 edition of Golombek's Capablanca), sometimes badly (Lyndon Laird's 1994 *My Chess Career*; de Firmian's 2006 *Chess Fundamentals*, which Winter says Capablanca "would obviously be devastated" by). The conversion of the canon was independent of FIDE; it was driven by the market fact that "chess books in the descriptive notation are becoming unmarketable." That market fact, in turn, was driven by a generation of players who had only ever learned algebraic.

---

## Sources

- Edward Winter, *Chess Notation* (Chess Notes compilation), https://www.chesshistory.com/winter/extra/notation.html — primary scholarly source on debates within English-language chess about notation, including the N/Kt/S question, the descriptive vs. algebraic correspondence in *Chess Notes* items 309, 388, 1062, 1090, 1448, and contemporaneous citations from *BCM*, *Chess Amateur*, *CHESS*, and *American Chess Bulletin*.
- Edward Winter, *Capablanca Goes Algebraic* (1997, expanded), https://www.chesshistory.com/winter/extra/capablanca.html — on the conversion of classic chess books to algebraic editions and the market pressures driving it.
- Wikipedia, *Algebraic notation (chess)*, https://en.wikipedia.org/wiki/Algebraic_notation_(chess) — on the Stamma 1737 priority claim, the 1843 *Handbuch* role, Staunton's 1847 credit to "Alexandre, Jaenisch and the Handbuch," the 1980 prevalence date, and the 1981 FIDE ruling.
- Wikipedia, *Descriptive notation*, https://en.wikipedia.org/wiki/Descriptive_notation — on the natural-language origins, Staunton's `P. to K's 4th.` formulation, Spanish/French variants, and a balanced treatment of the surviving advantages.
- Wikipedia, *Chess notation*, https://en.wikipedia.org/wiki/Chess_notation — overview of variants including Smith, UCI, ICCF numeric, and figurine algebraic.
- Wikipedia, *ICCF numeric notation*, https://en.wikipedia.org/wiki/ICCF_numeric_notation — on Wildt of Göttingen (c. 1803), Johann Koch, and adoption by the ICCF.
- Wikipedia, *Aleksandar Matanović* and *Chess Informant*, https://en.wikipedia.org/wiki/Aleksandar_Matanovi%C4%87 — for the 1966 founding of *Šahovski Informator* in Belgrade and its pioneering of figurine algebraic notation.
- Wikipedia, *Modern Chess Openings*, https://en.wikipedia.org/wiki/Modern_Chess_Openings — for MCO-13 (1990) as the inflection point at which English-language opening reference works finally adopted algebraic.
- Wikipedia, *Handbuch des Schachspiels* (German), https://de.m.wikipedia.org/wiki/Handbuch_des_Schachspiels — on the 1843 Bilguer / von der Lasa publication that standardized algebraic in German.
- FIDE Rules Commission, *Appendix C. Algebraic Notation*, https://rcc.fide.com/appendixc/ — the current authoritative ruling that FIDE recognizes algebraic only.
- Howard Staunton, *The Chess-Player's Handbook* (1847), available via Internet Archive: https://archive.org/details/chessplayershand00stau — primary source for the abbreviated `P. to K's 4th.` form and for the explicit credit to German authors for algebraic.
- Mark A. Lowery, *Numeric Notation (ICCF Correspondence Chess)*, https://markalowery.net/Chess/Notation/numeric.html — practical exposition of ICCF numeric, useful for understanding why correspondence chess never adopted figurine algebraic.
- *Chess Life*, March 2021: "In Praise of Descriptive Notation," https://pubs.royle.com/publication/?i=694016&article_id=3910759&view=articleBrowser — late nostalgia piece confirming the dating of Larry Evans / Andy Soltis as the last institutional holdouts.
- Chessprogramming wiki, *Algebraic Chess Notation*, https://www.chessprogramming.org/Algebraic_Chess_Notation — on the technical-computational logic that ruled descriptive out for chess engines.

A general scholarly caveat: chess historiography outside Edward Winter's *Chess Notes* and a handful of academic works (H. J. R. Murray's 1913 *A History of Chess*, Davidson's *A Short History of Chess*) is dominated by enthusiasts. Dates given for "when notation X switched to Y" in popular sources often vary by several years; the consensus dates above are corroborated across at least two independent sources each.
