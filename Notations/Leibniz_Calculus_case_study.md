# Leibniz's Calculus Notation vs. Newton's Fluxions: A Case Study

## The Two Notations

Newton and Leibniz arrived at the calculus by genuinely different conceptual routes, and those routes left fingerprints on their notation that shaped a century of mathematical practice.

**Leibniz's symbols.** Leibniz's earliest surviving manuscript with the integral sign is dated **29 October 1675** ("Analyseos tetragonisticae pars secunda"), in which he wrote: *"Utile erit scribi ∫ pro omnia, ut ∫l = omn. l, id est summa ipsorum l"* — "It will be useful to write ∫ for *omnia*, so ∫l = the sum of all the l's." The symbol is a long letter S for *summa* (sum). Two weeks later, on **11 November 1675** ("Methodi tangentium inversae exempla"), he first wrote `dx` after the integral, and the symbols `dx`, `dy`, and the ratio `dx/dy` appear in private form. Leibniz tried `ω`, `l`, and `y/d` before settling on `dy`. The notation reached print only with the **Nova methodus pro maximis et minimis** in *Acta Eruditorum*, October 1684 — six and a half cramped pages, riddled with typographical errors, introducing the rules `d(x+y) = dx+dy`, `d(xy) = x·dy + y·dx`, and the use of dx, dy as primitive infinitesimal differences. The integral sign first appeared in print in **"De geometria recondita…"** (*Acta Eruditorum*, June 1686).

**Newton's symbols.** Newton developed his "method of fluxions" during the 1665–66 *anni mirabiles* at Woolsthorpe during the plague closure of Cambridge. He thought of variables as *fluents* (flowing quantities of time) and their rates of change as *fluxions*. His early notation was various and shifting; the celebrated **dotted notation** (ẋ, ẍ, ẏ) — what 18th-century British writers literally called "pricked letters" — was actually a *late* invention, devised only in the **early 1690s**, well after Leibniz had publicly introduced `d`. The first significant publication of the dot notation was in Newton's *Tractatus de quadratura curvarum*, appended to the *Opticks* of 1704. *De methodis serierum et fluxionum* was completed in 1671 but published only posthumously in **1736**, in John Colson's English translation. Newton's reluctance to publish — partly burned by the 1672 optics controversy, partly committed to a geometrical-synthetic ideal modelled on Euclid — meant his analytical apparatus circulated for decades only as private letters and manuscripts.

**What each notation made easy.** Leibniz's `dy/dx` *looks* like a ratio of differences, which makes the chain rule appear as fraction cancellation (`dy/dx = (dy/du)(du/dx)`), separation of variables appear as algebraic manipulation (`f(y)dy = g(x)dx` → integrate both sides), and the substitution rule for integrals appear automatic. The integral sign visibly suggests an operation that *accumulates*; the differential `dx` after the integrand visibly labels the variable of integration. Newton's `ẋ` is compact for time-derivatives in mechanics (where it is still used in physics today) but is awkward for higher-order derivatives with respect to anything other than time, makes partial differentiation clumsy, and has no natural inverse symbol for integration (Newton's integral was a small vertical bar, or sometimes `x'` with a different meaning, none of which proved memorable).

## Independent Invention and the Priority Dispute

Newton conceived fluxions roughly 1665–66 but did not publish. Leibniz developed his differential calculus from 1672–76, almost certainly independently — he was in Paris under the tutelage of Huygens, working on summation of infinite series and Pascal's characteristic triangle. The Hanoverian archives (and the manuscript sequence Bertoloni Meli has edited) document Leibniz's October–November 1675 breakthrough in real time.

Tensions began with **Nicolas Fatio de Duillier's 1699** accusation that Leibniz had plagiarised Newton, escalated by **John Keill** in 1710, and culminated when Newton, as President of the Royal Society, packed an investigative committee with allies and **personally wrote** the report it issued: the **Commercium Epistolicum** (printed end of 1712, dated 1712, distributed 1713). The "anonymous" review of the *Commercium* in the *Philosophical Transactions* (1715) was likewise written by Newton. Leibniz never saw the *Commercium* until autumn 1714 and died in 1716 with his reputation in tatters in Britain.

Modern scholarship — especially **Domenico Bertoloni Meli's *Equivalence and Priority: Newton versus Leibniz*** (Oxford, 1993), which edits six previously unpublished Leibniz manuscripts of his first reading of the *Principia* — accepts independent invention. Bertoloni Meli's central image is striking: the difference between a Newtonian and a Leibnizian mathematician is "that between two computer programmers using different computer languages" — same outputs, radically different procedures.

## Geographic Divergence: Britain vs. Continent

The priority quarrel turned a technical question into a tribal one. After Leibniz's death, British mathematicians treated continued use of fluxion notation as a patriotic duty. The Continent — without that obligation — adopted Leibniz's notation almost universally by 1700.

**Continental uptake** was driven by an extraordinary marketing coup. **Guillaume de l'Hôpital's *Analyse des infiniment petits pour l'intelligence des lignes courbes*** (Paris, 1696) was the **first calculus textbook ever printed**. Its content was essentially **Johann Bernoulli's** *Lectiones de calculo differentialium* (1691–92), which Bernoulli had written for the Marquis under a paid retainer; the famous "L'Hôpital's rule" for 0/0 indeterminate forms is in fact Bernoulli's. The book was a runaway success, became the standard text for a century, and propagated Leibniz's notation among French, Swiss, Dutch, and Italian readers. **Jacob Bernoulli** corresponded directly with Leibniz from 1687, his brother **Johann** became Leibniz's most aggressive partisan, and the Bernoulli school at Basel trained the next generation — most consequentially **Leonhard Euler**, whose 800+ papers and treatises (*Introductio in analysin infinitorum* 1748, *Institutiones calculi differentialis* 1755, *Institutiones calculi integralis* 1768–70) effectively defined what calculus *was* for the 18th century. Euler systematised the function concept, popularised the symbol `f(x)`, and pushed Leibnizian notation into every corner of analysis. **Lagrange's *Mécanique analytique*** (1788) crowned this achievement: a complete reformulation of Newtonian mechanics in pure Leibnizian-Eulerian analysis, famously containing not a single diagram.

**British retention** of fluxions was reinforced by Newton's institutional dominance, by Colin **MacLaurin's *Treatise of Fluxions*** (1742) — written partly in response to Berkeley's *Analyst* — and by the structure of the Cambridge **Mathematical Tripos**, which used fluxion notation in examination questions. The cost was real isolation: by the 1780s, British students could not easily read Euler or Lagrange without first learning to translate.

## The British Reform: The Analytical Society

The reform was launched by three Cambridge undergraduates in **1812**: **Charles Babbage**, **John Herschel** (son of the discoverer of Uranus), and **George Peacock**. They formed the **Analytical Society** with the explicit, witty mission of replacing "the **dot-age** of the university" with "the principles of **pure D-ism**" — a triple pun on Newton's dot notation, the contemporary critique of Cambridge's intellectual senility ("dotage"), Leibniz's `d`, and "deism" versus "theism" in religious controversy.

The Society's deliverables:
- ***Memoirs of the Analytical Society*** (1813) — their one publication, with mathematical papers by Babbage and Herschel in Leibnizian notation.
- A **translation of Sylvestre-François Lacroix's** *Traité élémentaire de calcul différentiel et du calcul intégral* (1802), published 1816 as *An Elementary Treatise on the Differential and Integral Calculus*. Babbage translated the differential part; Peacock and Herschel jointly translated the integral part; Herschel wrote the Appendix; Peacock added explanatory notes.
- **Examination reform.** In **1817**, Peacock — appointed examiner in the Senate House — set Tripos questions using Leibnizian differential notation for the first time. He persuaded his colleague Richard Gwatkin of St John's to follow suit. The reform faced pushback (D.M. Peacock of Sedbergh complained in 1819 about "merely algebraic or analytical speculations" in public exams), but by the early 1820s Leibniz's notation was standard at Cambridge, and William Whewell helped lock it into the syllabus.

The Society itself dissolved in 1813–14 — it lasted barely two years — but its bibliographical legacy carried the reform.

## What Was Actually Lost: The Revisionist View

The standard textbook story goes: Britain, by stubborn loyalty to Newton, stagnated for roughly a century while the Continent (Bernoullis, Euler, d'Alembert, Lagrange, Laplace) ran away with mathematical physics. This was the view of Babbage and Herschel themselves, and it became orthodoxy.

**Niccolò Guicciardini's *The Development of Newtonian Calculus in Britain 1700–1800*** (Cambridge, 1989) sharply qualifies this story. Guicciardini argues:

- The "dot-age" image is propaganda largely by the Analytical Society reformers, who needed a stagnation narrative to justify their revolution.
- British mathematicians using fluxional methods produced real results: MacLaurin's *Treatise of Fluxions* (1742) is a rigorous defence and extension; Brook Taylor's series (1715) and **Taylor's theorem** are British work; Thomas Simpson, Roger Cotes, Abraham de Moivre, John Landen, Edward Waring all did substantive analysis.
- Between roughly 1687 and 1740, British and Continental mathematicians could **read each other's work** without major obstruction, switching between geometric and analytic registers. Guicciardini and Bertoloni Meli converge on this: the two calculi were *equivalent in expressive power*.
- The real British decline was institutional — a stagnant Cambridge curriculum, isolation from Continental journals, and a culture of geometric exposition modelled on the *Principia* — not the notation per se.
- Still, **by the 1790s** the gap was real. British students could not easily follow Lagrange's *Mécanique analytique* (1788) or Laplace's *Mécanique céleste* (1799–1825), both of which required fluent Leibnizian manipulation. When Britain wanted to catch up with celestial mechanics in the 1810s, the notation barrier was the visible obstacle.

So the honest reading: notation alone was not destiny, but combined with institutional inertia it produced a real, measurable lag of perhaps 30–50 years (not a full century) in analytical mechanics, partial differential equations, and probability theory.

## Why Leibniz's Notation Endured

Several genuine technical advantages, recognised by every working mathematician who used both:

1. **Algebraic suggestiveness.** `dy/dx` *looks* like a quotient. The chain rule `dy/dx = (dy/du)(du/dx)` is essentially unforgettable because it looks like cancellation. Newton's notation requires the chain rule to be stated as a separate theorem with no mnemonic structure.
2. **Variable of integration is explicit.** `∫f(x)dx` shows what's being integrated with respect to what. Newton's fluxion-integral notation does not naturally encode this.
3. **Separation of variables.** Communicated by Leibniz to Huygens in late 1691; the term *separatio indeterminatarum* was Johann Bernoulli's. The technique is essentially trivial in Leibniz's notation and awkward in Newton's.
4. **Higher-order and partial derivatives.** `d²y/dx²` and the partial `∂f/∂x` (a later Continental refinement) scale cleanly; `ẍ` cannot encode "second derivative with respect to *which* variable?"
5. **Substitution and change of variables in integrals.** Falls out of treating differentials as multiplicatively combinable objects.

Important caveat: Leibniz's *philosophical* foundation — actual infinitesimals as "dust-grain" quantities smaller than any real number but not zero — was incoherent under the standards of the time, as **Bishop George Berkeley** devastatingly showed in **The Analyst** (1734). Berkeley's barb — "And what are these fluxions? The velocities of evanescent increments? … May we not call them the ghosts of departed quantities?" — was aimed at Newton's fluxions explicitly, but **applied equally to Leibniz's `dx`**. Both systems had the same conceptual problem; Leibniz's notation merely papered over it more elegantly. Rigorous foundations came only with **Cauchy** (*Cours d'analyse*, 1821; ε-style limits in his 1820s lectures) and **Weierstrass** (the modern ε–δ definition, 1860s). Crucially, neither rigorisation forced a notation change — Leibniz's symbols proved compatible with the new foundations as a kind of suggestive shorthand whose original metaphysics could be quietly discarded.

## Alternatives That Lost

**Lagrange's prime notation.** In **Théorie des fonctions analytiques** (1797), Lagrange attempted to ground calculus *without* infinitesimals or limits, by defining the derivative as the coefficient of `h` in the Taylor expansion of `f(x+h)`. He introduced `f'(x)`, `f''(x)`, etc. — the prime notation. The foundational programme failed (Taylor series do not converge for all smooth functions), but the *notation* survived in pockets and is now the dominant convention when one wants to emphasise the derivative as itself a function, especially in real analysis, ODEs, and in elementary calculus pedagogy. So today we live with a **deliberate mixture**: Leibniz's `dy/dx` and `∫…dx` for manipulating expressions, Lagrange's `f'(x)` for talking about derivatives as objects, and Newton's `ẋ` retained in physics for time derivatives (and in some control theory and differential geometry contexts).

**Euler's `D` operator.** `Df`, `D²f` — useful, still found in operator theory and ODE textbooks, never displaced Leibniz.

**The geometric–synthetic style of Newton's *Principia*.** This was the deepest alternative — calculus done by limits of ratios of vanishing geometric magnitudes, without notation at all. It survived only as a stylistic curiosity.

## Scholarly Disagreements and Surprises

- **Bertoloni Meli vs. older historiography.** Older accounts (e.g., Augustus De Morgan in the 19th century, even some of Cajori) presented the priority dispute as a moral drama with a victim. Bertoloni Meli's manuscript-level scholarship shows that Leibniz had read parts of the *Principia* carefully, and that the two systems were genuinely equivalent in mathematical content — the dispute was about *language and priority*, not substance.
- **Guicciardini vs. the "century of stagnation" narrative.** The British decline story was over-told. British 18th-century mathematics was not sterile; it was differently focused (geometric, applied to navigation and astronomy, less analytically formal). The lag is real but more like 30 years than 100, and it is concentrated in the 1780s–1810s, not the whole century.
- **The dot notation was Newton's *late* invention.** Many readers assume Newton invented his fluxion symbol before Leibniz invented `d`. The opposite is true: Leibniz's `d` is from 1675, Newton's dot from the early 1690s. The British loyalty was to a symbol Newton invented partly *in response to* Leibniz's notational success.
- **L'Hôpital's textbook was Johann Bernoulli's.** The first calculus textbook is essentially ghost-written, and L'Hôpital's rule is Bernoulli's rule. Bernoulli protested publicly after L'Hôpital's death in 1704.
- **The Analytical Society's reform was carried out by undergraduates.** Babbage was 20, Herschel 20, Peacock 21 when they founded it. The successful reform of a century-old curriculum was launched by students — but only succeeded because Peacock later became an examiner and Whewell rose into administrative power.
- **Cajori's 1921 lecture** "The Spread of Newtonian and Leibnizian Notations of the Calculus" (Bulletin of the AMS, 1921) was the first rigorous mapping of which symbols appeared where and when. Cajori's *History of Mathematical Notations* (1928–29, 2 vols.) remains the definitive reference.
- **Berkeley's *Analyst* hurt Newton more than Leibniz.** Because British mathematicians felt obliged to defend fluxions, they spent decades (MacLaurin's 1742 *Treatise* being the great example) on foundational defence rather than analytical extension. Continental mathematicians simply ignored Berkeley and computed.
- **Rigorisation did not change notation.** The ε–δ revolution of Cauchy and Weierstrass made Leibniz's metaphysics obsolete but left his symbols untouched. The notation survived its philosophical foundation — a strong hint that *notational success and conceptual rigour are independent dimensions*.

## Sources

- Cajori, Florian. *A History of Mathematical Notations*, 2 vols. Open Court, 1928–29 (Dover reprint 1993).
- Cajori, Florian. "The Spread of Newtonian and Leibnizian Notations of the Calculus." *Bulletin of the American Mathematical Society* 27 (1921): 453–.
- Guicciardini, Niccolò. *The Development of Newtonian Calculus in Britain 1700–1800*. Cambridge University Press, 1989 (paperback 2003).
- Guicciardini, Niccolò. *Reading the Principia: The Debate on Newton's Mathematical Methods for Natural Philosophy from 1687 to 1736*. Cambridge University Press, 1999.
- Guicciardini, Niccolò. *Isaac Newton on Mathematical Certainty and Method*. MIT Press, 2009.
- Bertoloni Meli, Domenico. *Equivalence and Priority: Newton versus Leibniz, Including Leibniz's Unpublished Manuscripts on the Principia*. Clarendon Press / Oxford, 1993.
- Leibniz, G. W. "Nova methodus pro maximis et minimis…" *Acta Eruditorum* (Leipzig, Oct. 1684), 467–473.
- Leibniz, G. W. "De geometria recondita et analysi indivisibilium atque infinitorum." *Acta Eruditorum* (June 1686).
- Newton, Isaac. *Tractatus de quadratura curvarum*, appended to *Opticks* (London, 1704).
- Newton, Isaac. *The Method of Fluxions and Infinite Series*. Trans. John Colson, London, 1736 (manuscript 1671).
- L'Hôpital, Guillaume de. *Analyse des infiniment petits, pour l'intelligence des lignes courbes*. Paris, 1696.
- Bradley, R. E., Petrilli, S. J., and Sandifer, C. E. *L'Hôpital's Analyse des infiniments petits: An Annotated Translation with Source Material by Johann Bernoulli*. Springer, 2015.
- Berkeley, George. *The Analyst; or, A Discourse Addressed to an Infidel Mathematician*. London, 1734.
- Lagrange, J.-L. *Théorie des fonctions analytiques*. Paris, 1797.
- Lagrange, J.-L. *Méchanique analitique*. Paris, 1788.
- Lacroix, S.-F. *Traité élémentaire de calcul différentiel et du calcul intégral*. Paris, 1802. English trans. Babbage, Herschel, and Peacock, Cambridge, 1816.
- Royal Society of London. *Commercium epistolicum D. Johannis Collins, et aliorum, de analysi promota*. London, 1712 [1713]. (Authored, anonymously, by Newton.)
- *Memoirs of the Analytical Society*. Cambridge, 1813.
- Enros, Philip C. "The Analytical Society (1812–1813): Precursor of the Renewal of Cambridge Mathematics." *Historia Mathematica* 10 (1983): 24–47.
- Becher, Harvey W. "Woodhouse, Babbage, Peacock, and Modern Algebra." *Historia Mathematica* 7 (1980).
- Grattan-Guinness, Ivor. *The Development of the Foundations of Mathematical Analysis from Euler to Riemann*. MIT Press, 1970.
- O'Connor, J. J., and Robertson, E. F., eds. *MacTutor History of Mathematics Archive*, biographies of Leibniz, Newton, Jacob and Johann Bernoulli, Euler, Lagrange, L'Hôpital, MacLaurin, Babbage, Herschel, Peacock. University of St Andrews. (mathshistory.st-andrews.ac.uk)
- Miller, Jeff. "Earliest Uses of Symbols of Calculus." (jeff560.tripod.com/calculus.html), maintained reference.
- Cambridge Digital Library, Newton Papers, MS Add. 3960 (Fluxions) and MS Add. 3968 (Papers Relating to the Dispute Respecting the Invention of Fluxions).
- The Newton Project, Oxford (newtonproject.ox.ac.uk), "An account of the Commercium Epistolicum" NATP00352.
