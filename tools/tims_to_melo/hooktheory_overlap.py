# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Freeze and resolve the Rock Corpus/Sheet Sage HookTheory overlap."""

from __future__ import annotations

import csv
from dataclasses import dataclass
import re
from pathlib import Path
import unicodedata
from typing import Any, Iterable, Mapping


ROCK_OVERLAP_IDS = tuple(
    """1999 a_change_is_gonna_come a_day_in_the_life a_hard_days_night
    a_whiter_shade_of_pale all_along_the_watchtower all_apologies back_in_black
    be_my_baby billie_jean bitter_sweet_symphony bizarre_love_triangle
    blitzkrieg_bop bohemian_rhapsody born_to_be_wild bridge_over_troubled_water
    brown_eyed_girl california_dreamin california_girls changes come_as_you_are
    dancing_queen dont_worry_baby dream_on earth_angel eleanor_rigby enter_sandman
    every_breath_you_take everyday_people fake_plastic_trees folsom_prison_blues
    for_what_its_worth georgia_on_my_miind gimme_shelter go_your_own_way
    god_only_knows god_save_the_queen good_vibrations hallelujah help heroes
    hey_jude hot_stuff hotel_california hound_dog house_of_the_rising_sun
    i_believe_i_can_fly i_cant_make_you_love_me i_got_you
    i_heard_it_through_the_grapevine i_saw_her_standing_there
    i_still_havent_found_what_im_looking_for i_walk_the_line i_wanna_be_sedated
    i_want_to_hold_your_hand i_want_you_back imagine in_bloom in_my_life
    johnny_b_goode jumpin_jack_flash layla let_it_be lets_get_it_on
    lets_stay_together light_my_fire like_a_rolling_stone little_red_corvette
    living_for_the_city london_calling long_tall_sally lose_yourself
    losing_my_religion louie_louie love_will_tear_us_apart maybellene my_girl
    no_woman_no_cry norwegian_wood nothing_compares_2_u one paint_it_black
    paranoid_android proud_mary purple_rain redemption_song respect ring_of_fire
    river_deep_mountain_high rock_around_the_clock satisfaction september_gurls
    shake_rattle_and_roll she_loves_you smells_like_teen_spirit stairway_to_heaven
    stand_by_me strawberry_fields_forever superstition suspicious_minds
    sweet_child_o_mine tears_in_heaven thatll_be_the_day thats_all_right the_boxer
    the_dock_of_the_bay the_sounds_of_silence the_weight tutti_frutti
    up_on_the_roof whats_going_on when_doves_cry while_my_guitar_gently_weeps
    whole_lotta_shakin_goin_on with_or_without_you wont_get_fooled_again yesterday
    you_cant_always_get_what_you_want you_really_got_me your_song""".split()
)

_ARTIST_ALIASES = {
    "bob-marley-and-wailers": "bob-marley",
    "ike-and-tina-turner": "tina-turner",
    "jimi-hendrix-experience": "jimi-hendrix",
    "prince-and-revolution": "prince",
    "r-e-m": "rem",
}
_TITLE_ALIASES = {
    "bitter-sweet-symphony": "bittersweet-symphony",
    "georgia-on-my-miind": "georgia",
    "i-got-you-i-feel-good": "i-feel-good",
    "i-heard-it-through-grapevine": "heard-it-through-grapevine",
    "living-for-city": "livin-for-city",
    "norwegian-wood-this-bird-has-flown": "norwegian-wood",
    "nothing-compares-2-u": "nothing-compares-2u",
    "sounds-of-silence": "sound-of-silence",
    "thats-all-right": "thats-alright",
    "were-gonna-rock-around-clock": "rock-around-clock",
}


@dataclass(frozen=True)
class OverlapSong:
    """One Rock identity and every equivalent HookTheory source slug."""

    rock_song_id: str
    title: str
    artist: str
    hooktheory_pairs: tuple[tuple[str, str], ...]


def normalized_slug(value: str) -> str:
    """Normalize punctuation while retaining words needed for identity."""
    text = unicodedata.normalize("NFKD", value).encode("ascii", "ignore").decode()
    text = text.lower().replace("&", " and ").replace("'", "")
    text = re.sub(r"\bthe\b", " ", text)
    return re.sub(r"[^a-z0-9]+", "-", text).strip("-")


def _artist_key(value: str) -> str:
    normalized = normalized_slug(value)
    return _ARTIST_ALIASES.get(normalized, normalized)


def _title_key(value: str) -> str:
    normalized = normalized_slug(value)
    return _TITLE_ALIASES.get(normalized, normalized)


def _rock_rows(path: Path) -> dict[str, tuple[str, str]]:
    rows: dict[str, tuple[str, str]] = {}
    with path.open(encoding="utf-8") as handle:
        for row in csv.reader(handle, delimiter="\t"):
            if len(row) >= 6 and row[0]:
                rows[row[0]] = (row[2], row[3])
    return rows


def resolve_overlap(
    rock_list: Path, hooktheory_items: Iterable[Mapping[str, Any]]
) -> tuple[OverlapSong, ...]:
    """Resolve the preregistered 120 identities or fail on any ambiguity."""
    available: dict[tuple[str, str], set[tuple[str, str]]] = {}
    for item in hooktheory_items:
        metadata = item.get("hooktheory") or {}
        pair = (str(metadata.get("artist", "")), str(metadata.get("song", "")))
        key = (_artist_key(pair[0]), _title_key(pair[1]))
        available.setdefault(key, set()).add(pair)
    rock_rows = _rock_rows(rock_list)
    resolved: list[OverlapSong] = []
    for rock_song_id in ROCK_OVERLAP_IDS:
        try:
            title, artist = rock_rows[rock_song_id]
        except KeyError as exc:
            raise ValueError(f"Rock list lacks preregistered song {rock_song_id!r}") from exc
        key = (_artist_key(artist), _title_key(title))
        pairs = tuple(sorted(available.get(key, ())))
        if not pairs:
            raise ValueError(
                f"no HookTheory identity for {rock_song_id!r} ({artist!r}, {title!r})"
            )
        resolved.append(OverlapSong(rock_song_id, title, artist, pairs))
    return tuple(resolved)


def pair_identity_map(songs: Iterable[OverlapSong]) -> dict[tuple[str, str], str]:
    """Map every HookTheory slug pair to its single Rock song identifier."""
    result: dict[tuple[str, str], str] = {}
    for song in songs:
        for pair in song.hooktheory_pairs:
            previous = result.setdefault(pair, song.rock_song_id)
            if previous != song.rock_song_id:
                raise ValueError(f"HookTheory pair {pair!r} maps to two Rock identities")
    return result
