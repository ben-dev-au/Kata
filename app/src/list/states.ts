// SPDX-License-Identifier: AGPL-3.0-or-later
import type { CardState } from "../core/api";

/** A card state in words. */
export const STATE_NAMES: Readonly<Record<CardState, string>> = { new: "New", learning: "Learning", mastered: "Mastered", due: "Due" };
