# Round 2 Verdicts: Algebraic Chess Notation vs. Descriptive Notation

A fresh, unbiased test of 16 hypotheses against the historical record (c. 1737–2000s). Verdicts based on independent web research (Wikipedia, Edward Winter's *Chess Notes*, FIDE Rules Commission, *ChessBase*, *Chess.com*, Chessprogramming Wiki, McCrary "History of Chess Notation," and primary 1915 *Chess Amateur* citations).

---

## H1 — Killer application
**Verdict:** PROVED
**Reasoning:** Algebraic enabled two tasks descriptive could not perform adequately. First, computer chess: programmers from the 1960s onward used algebraic to "save space" in memory-constrained systems, and the UCI/Chess Engine Communication Protocol literally *requires* coordinate algebraic (e2e4, e7e8q) — descriptive's perspective-relative ranks are unparseable for an engine without re-anchoring after every half-move. Second, international/cross-lingual databases and reference works: the *Encyclopaedia of Chess Openings* (1974–79) and *Chess Informant* (1966) explicitly chose figurine algebraic precisely to be readable without translation across Cyrillic, German, English, Spanish, etc. PGN (1993) and ChessBase's CBH format both presuppose algebraic. Descriptive cannot do these things — its file letters (KB, QR) are English/French/Spanish-specific, and its shifting ranks defeat fixed-square indexing.

## H2 — Textbook, not journal
**Verdict:** PROVED
**Reasoning:** The decisive propagation vehicles were reference/pedagogical corpora, not periodicals. *Chess Informant* (1966) and the *Encyclopaedia of Chess Openings* (1974) were the "learning corpus" through which serious players studied openings — and they were figurine algebraic only. *Modern Chess Openings* (MCO), the dominant English-language opening reference, did not switch until MCO-13 in 1990 — and that switch is widely cited as the moment algebraic became inescapable for English-speaking tournament players. Batsford's catalog flip in the 1980s (re-publishing Tal, Petrosian, Capablanca, Alekhine in algebraic) similarly drove adoption. *Chess Life* magazine (a journal) lagged — Larry Evans and Andy Soltis kept descriptive columns into the early 2000s, well after the textbook corpus had moved.

## H3 — Format-fit
**Verdict:** PROVED
**Reasoning:** Figurine algebraic notation (pioneered by *Informant* in 1966, anticipated by Count Robiano's 1846 "notation parlante") was a genuine typographic invention — small piece glyphs replacing language-dependent letters — and it was critical: it allowed one printed book to serve every national chess federation. Without figurines, "N/S/C/K/T" piece letters would have re-fragmented the literature along linguistic lines. On the digital side, PGN (1993) and FEN are ASCII line-formats that fit perfectly with email, Usenet, and file storage; descriptive's "P-K4" with hyphens and slashes was less standardizable. The format constraint of one international book and one database file format clearly mattered.

## H4 — Environmental forcing
**Verdict:** PROVED (with both forcings operating, neither alone sufficient)
**Reasoning:** Two environments forced the change, and the evidence suggests both were necessary. International chess pressure existed from the 19th century — the German *Handbuch des Schachspiels* (1843) and Russian/Yugoslav literature were already algebraic — yet this *alone* did not move the English-speaking world for ~130 years. The decisive acceleration coincides with computer chess and databases (1970s–1990s): once ChessBase (1986), PGN (1993), and engines existed, descriptive became literally non-functional. The pre-computer international forcing produced *Informant* (1966) and FIDE 1981; the computer forcing produced the post-1990 lock-in (MCO-13 in 1990, Batsford catalog flip). Neither alone explains the timing; together they do.

## H5 — Decree ratifies, doesn't initiate
**Verdict:** PROVED
**Reasoning:** FIDE's 1981 ruling came *fifteen years after* Chess Informant (1966) had already established figurine algebraic as the de facto international standard for serious opening work, and after Wikipedia notes algebraic "had become the prevalent notation" in English publications "by 1980." FIDE ratified an existing reality; it did not create one. The USCF's 1970s campaign is harder to read but consistent: USCF pushed for adoption while a substantial fraction of members resisted ("angry letters... begging the United States Chess Federation not to adopt the 'Commie' algebraic form"). The decree (FIDE 1981) was downstream of the working professional/reference corpus.

## H6 — Institutional gateway
**Verdict:** PROVED
**Reasoning:** Three gateways were captured in succession. (1) The German *Handbuch des Schachspiels* (1843) made algebraic the standard German-language reference — Staunton himself credited "Alexandre, Jaenisch and the Handbuch." (2) *Chess Informant* / Šahovski Informator (1966) captured the international elite-game-collection gateway. (3) Major English-language publishers — Batsford in the 1980s, Random House's *MCO-13* in 1990 — captured the textbook gateway. FIDE (1981) was the last gateway, not the first. The pattern is gateway-by-gateway, not single-capture.

## H7 — Demonstration moment
**Verdict:** MIXED
**Reasoning:** There is no single dramatic "demonstration moment" comparable to Mendeleev predicting gallium. The strongest candidates are diffuse: *Informant* volumes (1966 onward) literally demonstrated that one book could be read across all national languages — a function descriptive simply could not perform. Computer chess engines (Deep Thought, later Deep Blue 1997) implicitly demonstrated that descriptive was unprogrammable. But neither was a single moment widely cited at the time as "the proof." The transition was incremental rather than punctuated, which weakens the hypothesis for this case.

## H8 — Senior-reputation resistance
**Verdict:** PROVED
**Reasoning:** Resistance was concentrated in senior English-language writers with reputations built on descriptive: Reinfeld and Chernev's classic instructional corpora were descriptive-native (Chernev's *Most Instructive Games* exists in both versions because descriptive was the original). Larry Evans and Andy Soltis held *Chess Life* columns in descriptive "until the early 2000s" — both established Grandmasters/IMs with decades of descriptive output. The 1915 *Chess Amateur* episode shows a second resistance pattern (W. Moffat's editorials condemning "the German method" as "stupidity and clumsiness") that combined senior-figure reputation with patriotic identity. Both layers of resistance — senior writers and ideological/identity attachment — are confirmed.

## H9 — Notation beats foundation
**Verdict:** MIXED (the case is too philosophically thin to test cleanly)
**Reasoning:** Chess lacks a philosophical foundation in the calculus/physics sense, so the hypothesis is hard to apply. That said, algebraic's coordinate system has a stronger formal justification — a single fixed name per square is bijective with the board's state space, which is the "right" abstraction for any computational treatment. Descriptive's perspective-relative system fails this test (the same square has two names, K4/K5). One could read this as algebraic *winning because* it had the better "foundation," which would *disprove* the H9 framing. But adoption was clearly driven by use cases (computers, international print), not by philosophical argumentation about coordinate systems — which would *support* H9. Evidence cuts both ways.

## H10 — Absorption, not replacement
**Verdict:** PROVED
**Reasoning:** Descriptive-style vocabulary survives extensively in spoken/strategic chess language: "kingside," "queenside," "queen's knight," "king's rook," "K-side castling," "queen's pawn opening," "king's gambit" — all are descriptive-notation residues kept as spatial/strategic labels. Old instructional maxims ("knights before bishops," "develop minor pieces toward the center") use descriptive geography even when written in algebraic notation. Edward Winter and others note that classic books (Capablanca, Alekhine, Nimzowitsch) circulate in both algebraicized and original descriptive editions, with the descriptive editions retained for historical/citation reasons. Descriptive persists in narrow but real contexts.

## H11 — Generational turnover
**Verdict:** PROVED
**Reasoning:** The timescale (Informant 1966 → MCO-13 1990 → Evans/Soltis hold-outs early 2000s ≈ 35–37 years) is exactly one generation. Multiple sources confirm the generational pattern explicitly: "in the late 1960s, all the young players already used algebraic notation, while older generations held onto descriptive." Resistance was concentrated in writers who learned chess pre-1960 (Reinfeld, Chernev, Evans, Soltis); adoption was effortless for those who learned post-1980. The hold-outs died/retired out rather than being converted. Classic Planckian generational replacement.

## H12 — Named ontology
**Verdict:** PROVED
**Reasoning:** Algebraic introduced a *richer* explicit ontology than descriptive offered. File letters a–h and rank numbers 1–8 give each square a single canonical name (64 named atoms). The *Informant* symbol system (!, !?, ⩲, ±, +−, ∞, →, △, ⌓, etc.) gave evaluation-of-position and quality-of-move *their own named vocabulary*, encoded in PGN as Numeric Annotation Glyphs (NAGs $1, $2, …). ECO codes (A00–E99) provide a 500-cell named ontology for openings. Descriptive had file names (KR, KN, KB, K, Q, QB, QN, QR) but no analogous evaluation vocabulary and no opening-classification system. The named-ontology richness of the algebraic stack is dramatically greater.

## H13 — Visual substrate
**Verdict:** MIXED
**Reasoning:** The chess board is itself the visual substrate; both notations are textual *descriptions* of board positions. Algebraic's fixed (file, rank) coordinates map directly onto a Cartesian grid that anyone can mentally overlay on the board — arguably enabling more direct visualization. Strong players report "seeing" e4 as a literal square, whereas P-K4 requires perspective rotation. However, this is a cognitive claim with limited empirical support in the sources I found; the historical literature emphasizes typographic/computational reasons for the switch, not cognitive ones. The hypothesis is plausible but not strongly evidenced in my research.

## H14 — Convergent invention
**Verdict:** PROVED
**Reasoning:** Algebraic notation had multiple independent or quasi-independent inventors over more than a century. Stamma (1737, in Aleppo→France→England) used squares a1–h8 with "p" for pawn. Moses Hirschel (1780s) introduced piece letters. Allgaier and Aaron Alexandre (1810s) added castling notation. Jaenisch (Russian) and the *Handbuch* tradition (1843) consolidated long algebraic. Count Robiano (1846) invented figurine "notation parlante." Modern figurine algebraic in *Informant* (1966) revived Stamma's "totally international" idea. Stamma "failed in England" specifically because Philidor defeated him in their 1747 match, and Philidor's descriptive-style book became dominant in English markets — a contingent historical accident, not a flaw in the notation.

## H15 — Elite-use cascade
**Verdict:** MIXED
**Reasoning:** Elite use (top players, *Informant* annotators) was established by ~1966–1970. Popular English-language publications still hadn't fully switched by 1980 (MCO-13 was 1990; Evans/Soltis kept descriptive into the 2000s). The elite-to-mass lag is therefore ~15–25 years, not the predicted ~10 years. The cascade did happen, but slowly, and only after the digital industry locked it in (post-1986 ChessBase, 1993 PGN). The hypothesis is directionally correct but the timescale is too long to count as a clean confirmation of "within ~1 decade."

## H16 — Industrial / economic coupling
**Verdict:** PROVED
**Reasoning:** The chess software/database industry is what made the switch irreversible. ChessBase founded 1986; ChessBase 1.0 shipped 1987 on Atari ST; PGN standardized 1993; UCI engine protocol locks in coordinate algebraic. By the early 1990s, every serious tournament player used a database for opening preparation — and the database spoke only algebraic. Edward Winter documents that "chess books in descriptive notation became less marketable over time, leading publishers to convert classic works to algebraic" — pure economic forcing. Once Batsford, Random House (MCO-13), and ChessBase/Informant industry-locked algebraic, descriptive could not be economically supported even if individual writers preferred it. The reform became literally irreversible by ~1995.

---

## Summary Table

| Hyp. | Short name | Verdict |
|------|-----------|---------|
| H1 | Killer application | PROVED |
| H2 | Textbook, not journal | PROVED |
| H3 | Format-fit | PROVED |
| H4 | Environmental forcing | PROVED |
| H5 | Decree ratifies | PROVED |
| H6 | Institutional gateway | PROVED |
| H7 | Demonstration moment | MIXED |
| H8 | Senior-reputation resistance | PROVED |
| H9 | Notation beats foundation | MIXED |
| H10 | Absorption, not replacement | PROVED |
| H11 | Generational turnover | PROVED |
| H12 | Named ontology | PROVED |
| H13 | Visual substrate | MIXED |
| H14 | Convergent invention | PROVED |
| H15 | Elite-use cascade | MIXED (timescale too long) |
| H16 | Industrial coupling | PROVED |

**Score:** 11 PROVED, 4 MIXED, 0 DISPROVED.

---

## Most clearly proved
- **H4 (environmental forcing)** — two distinct environments (international print, then computers) forcing the change in two stages.
- **H11 (generational turnover)** — 35-year transition matches one generation almost exactly; explicit "young vs. old" testimony.
- **H14 (convergent invention)** — Stamma, Hirschel, Allgaier/Alexandre, Jaenisch, the *Handbuch* tradition, Robiano, *Informant*: at least six independent or quasi-independent contributions to what became modern figurine algebraic.
- **H16 (industrial coupling)** — once ChessBase/PGN/UCI existed, the economic case for descriptive collapsed irreversibly.

## Most clearly mixed / weakened
- **H7 (demonstration moment)** — no single dramatic moment; the transition was diffuse. This case weakens the general hypothesis that reform requires a punctuated demonstration.
- **H15 (elite-use cascade)** — elite use (1966) to popular adoption (1990–2000) took ~25–35 years, not ~10. The cascade exists but is much slower than the hypothesis predicts; in this case, the lock-in required the parallel arrival of the computer industry, not just elite preference.
- **H13 (visual substrate)** — cognitively plausible but not strongly evidenced in the historical record; the switch was rationalized in typographic/computational terms, not cognitive ones.
- **H9 (notation beats foundation)** — chess lacks a "foundation" in the calculus/physics sense, and algebraic arguably had the better formal justification (single bijective coordinate system), making the hypothesis hard to test cleanly here.

No hypothesis was clearly *disproved* by this case. H7 is the most weakened; H15 needs a longer-timescale revision.

---

## Sources

- [Algebraic notation (chess) — Wikipedia](https://en.wikipedia.org/wiki/Algebraic_notation_(chess))
- [Descriptive notation — Wikipedia](https://en.wikipedia.org/wiki/Descriptive_notation)
- [Chess notation — Wikipedia](https://en.wikipedia.org/wiki/Chess_notation)
- [Philipp Stamma — Wikipedia](https://en.wikipedia.org/wiki/Philipp_Stamma)
- [Encyclopaedia of Chess Openings — Wikipedia](https://en.wikipedia.org/wiki/Encyclopaedia_of_Chess_Openings)
- [Modern Chess Openings — Wikipedia](https://en.wikipedia.org/wiki/Modern_Chess_Openings)
- [ChessBase — Wikipedia](https://en.wikipedia.org/wiki/ChessBase)
- [Portable Game Notation — Wikipedia](https://en.wikipedia.org/wiki/Portable_Game_Notation)
- [Larry Evans (chess player) — Wikipedia](https://en.wikipedia.org/wiki/Larry_Evans_(chess_player))
- [Howard Staunton — Wikipedia](https://en.wikipedia.org/wiki/Howard_Staunton)
- [Chess annotation symbols — Wikipedia](https://en.wikipedia.org/wiki/Chess_annotation_symbols)
- [Edward Winter, "Chess Notation"](https://www.chesshistory.com/winter/extra/notation.html)
- [Edward Winter, "Capablanca Goes Algebraic"](https://www.chesshistory.com/winter/extra/capablanca.html)
- [Robert John McCrary, "The History of Chess Notation" (PDF)](https://sites.pitt.edu/~schach/News/PA/Shippensburg_March_2003.pdf)
- [FIDE Rules Commission, Appendix C: Algebraic Notation](https://rcc.fide.com/appendixc/)
- [Algebraic Chess Notation — Chessprogramming Wiki](https://www.chessprogramming.org/Algebraic_Chess_Notation)
- [ChessBase (Database) — Chessprogramming Wiki](https://www.chessprogramming.org/ChessBase_(Database))
- [Portable Game Notation — Chessprogramming Wiki](https://www.chessprogramming.org/Portable_Game_Notation)
- [Chess.com, "The Creator of Algebraic Chess Notation"](https://www.chess.com/article/view/the-creator-of-algebraic-chess-notation)
- [Chess.com, "The Ghost of Descriptive Notation"](https://www.chess.com/article/view/the-ghost-of-descriptive-notation)
- [Chess.com Forum, "Mourning the Demise of Descriptive Notation"](https://www.chess.com/forum/view/general/mourning-the-demise-of-descriptive-notation)
- [Chess-Poster.com, "Figurine Algebraic Notation"](https://www.chess-poster.com/english/history/figurine_algebraic_notation.htm)
- [TheChessWorld, "Portable Chess Game Notation (PGN): Complete Guide"](https://thechessworld.com/articles/general-information/portable-chess-game-notation-pgn-complete-guide/)
- [Knights Chess Club, "The History of Notation"](https://www.knightschessclub.org/the_history_of_notation.html)
- [Remote Chess Academy, "History of Chess Notation"](https://chess-teacher.com/history-of-chess-notation/)
- [Chess Life, March 2021, "In Praise Of Descriptive Notation"](https://pubs.royle.com/article/In+Praise+Of+Descriptive+Notation/3910759/694016/article.html)
