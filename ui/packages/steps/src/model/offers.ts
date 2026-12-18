/**
 * @file Prepares what the engine says may stand at a position for the editor's
 * lists, and nothing else: the calls it offers grouped by family with their
 * hints and reasons, which candidates fit a slot, and what the options of an
 * entry may be set to. Every verdict is read off the engine's answer; no rule
 * about a dtype is worked out here.
 */

import type {
  CandidateRequest,
  ChosenOption,
  DefaultArgumentView,
  EndingView,
  EntryView,
  FitsView,
  NamedArgumentView,
  LiteralView,
  OffersView,
  OptionsView,
  ReadingsView,
  RefusalView,
  WrapsView,
} from '@dageist/host';

import type { Catalogue } from './catalogue';
import { conditionId } from './catalogue';
import { COLUMN_ID, LITERAL_ID } from './doc';
import { editorLimit } from './limits';

/** Returns the first line of `reason`, which is what Polars says before it prints more. */
export function shortReason(reason: string): string {
  return (reason.split('\n')[0] ?? reason).trim();
}

/** Returns the words for a refusal, briefly. */
export function refusalWords(refusal: RefusalView): string {
  return shortReason(refusal.reason);
}

/** Whether an expression may end where a call leaves it. */
export type Ends =
  | { readonly kind: 'allowed' }
  | { readonly kind: 'refused'; readonly reason: string }
  | { readonly kind: 'notKnown' };

/** Returns whether the expression may end, from the engine's answer. */
export function endsOf(ending: EndingView): Ends {
  switch (ending.kind) {
    case 'allowed':
      return { kind: 'allowed' };
    case 'refused':
      return { kind: 'refused', reason: refusalWords(ending.refusal) };
    case 'notKnown':
      return { kind: 'notKnown' };
    default:
      return ending satisfies never;
  }
}

/** Who stopped a row from being picked. */
export type Stopped = 'engine' | 'editor';

/** One call the engine offers at a position, as a row of a list. */
export interface PreparedOffer {
  /** The identifier the catalogue gives the entry. */
  readonly id: string;
  /** The name the catalogue shows it by. */
  readonly name: string;
  readonly hint: string;
  readonly family: string;
  /** Why it cannot be picked, or `null` when it can. */
  readonly reason: string | null;
  /** Who stopped it: the engine refuses the call there, or the editor cannot draw it. */
  readonly stoppedBy: Stopped | null;
  /** Whether an expression may end at the call. `notKnown` for a call that is refused. */
  readonly ends: Ends;
  /**
   * What a method that may stand is first given for its first parameter, if the tables allow
   * Polars' default.
   */
  readonly argument: DefaultArgumentView | null;
  /**
   * The first parameter left out when the method is added, which holds Polars' default, or `null`.
   */
  readonly leftOut: string | null;
  /** The parameters the method is added with as slots to fill, besides its argument. */
  readonly slots: readonly string[];
}

/** The calls of one family. */
export interface PreparedFamily {
  readonly key: string;
  /** What the catalogue calls the family. */
  readonly title: string;
  readonly offers: readonly PreparedOffer[];
}

/**
 * Prepares the calls of `view` whose entries apply to one of `applies`,
 * grouped by family. The groups go from the shortest to the longest, so a long
 * one never hides a short one, and the families of a length keep the
 * catalogue's order. The calls of a family are in the engine's order. A call
 * the engine refuses carries the engine's reason, and one it allows but the
 * editor cannot draw carries the editor's.
 */
export function prepareOffers(
  catalogue: Catalogue,
  view: OffersView,
  applies: ReadonlyArray<EntryView['applies']>,
): PreparedFamily[] {
  const families = catalogue.view.families.map((family) => ({
    key: family.key,
    title: family.title,
    offers: [] as PreparedOffer[],
  }));
  for (const offered of view.entries) {
    const entry = catalogue.entries.get(offered.entry);
    if (entry === undefined || !applies.includes(entry.applies)) continue;
    const family = families.find((found) => found.key === entry.family);
    if (family === undefined) continue;
    const { verdict } = offered;
    const limit = verdict.kind === 'allowed' ? editorLimit(entry) : null;
    family.offers.push({
      id: entry.id,
      name: entry.name,
      hint: entry.hint,
      family: entry.family,
      reason: verdict.kind === 'refused' ? refusalWords(verdict.refusal) : limit,
      stoppedBy: verdict.kind === 'refused' ? 'engine' : limit === null ? null : 'editor',
      ends: verdict.kind === 'allowed' ? endsOf(verdict.ending) : { kind: 'notKnown' },
      argument: verdict.kind === 'allowed' ? offered.argument : null,
      leftOut: verdict.kind === 'allowed' ? offered.leftOut : null,
      slots: verdict.kind === 'allowed' ? offered.unsetParameters : [],
    });
  }
  const present = families.filter((family) => family.offers.length > 0);
  present.sort((left, right) => left.offers.length - right.offers.length);
  return present;
}

/** Prepares the methods of `view`, by family: the calls that may follow what comes before. */
export function methodFamilies(catalogue: Catalogue, view: OffersView): PreparedFamily[] {
  return prepareOffers(catalogue, view, ['expression']);
}

/**
 * Returns whether the entry called `id` is a function the editor begins an expression with besides
 * a column and a literal, which have lists of their own: `when`, which begins a condition, and
 * every function the catalogue gives to begin an expression. The view keeps no list of which.
 */
function isRootFunction(catalogue: Catalogue, id: string): boolean {
  if (id === COLUMN_ID || id === LITERAL_ID) return false;
  const entry = catalogue.entries.get(id);
  return entry !== undefined && (entry.applies === 'function' || id === conditionId('when'));
}

/**
 * Returns the offers of the functions ordered for a list: `when` first, which begins most
 * expressions that are more than a value, then the others by the words the catalogue shows them by.
 */
export function orderedRoots(offers: readonly PreparedOffer[]): PreparedOffer[] {
  const rank = (offered: PreparedOffer): number => (offered.id === conditionId('when') ? 0 : 1);
  const ordered = offers.slice();
  ordered.sort((left, right) => {
    if (rank(left) !== rank(right)) return rank(left) - rank(right);
    if (left.name === right.name) return 0;
    return left.name < right.name ? -1 : 1;
  });
  return ordered;
}

/**
 * Prepares the functions of `view` that the editor begins an expression with besides a column, an
 * input and a literal, which the engine allows or refuses at the position, each with the engine's
 * reason where it refuses, in the order `orderedRoots` gives.
 */
export function rootOffers(catalogue: Catalogue, view: OffersView): PreparedOffer[] {
  return orderedRoots(
    prepareOffers(catalogue, view, ['function', 'condition'])
      .flatMap((family) => family.offers)
      .filter((offered) => isRootFunction(catalogue, offered.id)),
  );
}

/**
 * Prepares the functions of `view` that the editor begins an expression with, which the engine
 * allows or refuses as the one that holds the expression so far as its first value, each with the
 * engine's reason where it refuses, in the order `orderedRoots` gives. A row says where an
 * expression may not end, as the rows of the list where an expression begins do: it is the function
 * alone that ends there, where no method follows it.
 */
export function wrapOffers(catalogue: Catalogue, view: WrapsView): PreparedOffer[] {
  return rootOffers(catalogue, {
    insertionPoint: view.insertionPoint,
    entries: view.entries.map((held) => ({
      entry: held.entry,
      verdict: held.verdict,
      argument: null,
      leftOut: null,
      unsetParameters: [],
    })),
  });
}

/** What the engine says of a candidate in a slot. */
export interface PreparedFit {
  /** The dtype the engine gave the candidate, or `null` where the tables cover none. */
  readonly dtype: string | null;
  /** Why the candidate cannot be picked, or `null` when it can. */
  readonly reason: string | null;
  /** Whether an expression may end at the candidate, where the candidate begins an expression. */
  readonly ends: Ends | null;
}

/** Returns what tells a candidate from the others in a request. */
export function candidateKey(candidate: CandidateRequest): string {
  return JSON.stringify(candidate);
}

/**
 * Prepares what the engine said of `candidates`, in the order they were
 * asked, by the key of each. A candidate the tables cover no class of is not
 * refused: the engine says nothing of it, and the step it is in is judged when
 * it runs. `starts` says whether the candidates begin an expression, which is
 * when the verdict says whether the expression may end there.
 */
export function prepareFits(
  candidates: readonly CandidateRequest[],
  view: FitsView,
  starts: boolean,
): ReadonlyMap<string, PreparedFit> {
  const prepared = new Map<string, PreparedFit>();
  for (const [index, candidate] of candidates.entries()) {
    const fit = view.fits[index];
    if (fit === undefined) continue;
    if (fit.kind === 'unjudged') {
      prepared.set(candidateKey(candidate), { dtype: null, reason: null, ends: null });
      continue;
    }
    const { verdict } = fit;
    prepared.set(candidateKey(candidate), {
      dtype: fit.dtype,
      reason: verdict.kind === 'refused' ? refusalWords(verdict.refusal) : null,
      ends: starts && verdict.kind === 'allowed' ? endsOf(verdict.ending) : null,
    });
  }
  return prepared;
}

/** One way typed input is parsed, as a row of a list shows it. */
export type PreparedReading =
  | {
      readonly kind: 'read';
      /** What the input is parsed as. */
      readonly literal: LiteralView;
      /** The dtype the engine gave it, or `null` where it has none. */
      readonly dtype: string | null;
      /** Why it cannot be picked in the slot that was asked about, or `null` when it can. */
      readonly reason: string | null;
      /** Whether an expression may end at it, where it begins an expression. */
      readonly ends: Ends | null;
    }
  /** The input is not what it was typed into, for this reason. */
  | { readonly kind: 'unread'; readonly reason: string };

/**
 * Prepares how the engine parsed typed input, in the order it offers the
 * readings. A reading the tables cover no class of is not refused: the engine
 * says nothing of it in the slot, and the step it is in is judged when it
 * runs. `starts` says whether the readings begin an expression, which is when
 * the verdict says whether the expression may end there.
 */
export function prepareReadings(view: ReadingsView, starts: boolean): readonly PreparedReading[] {
  return view.readings.map((reading): PreparedReading => {
    if (reading.kind === 'unread') return { kind: 'unread', reason: shortReason(reading.reason) };
    const verdict = reading.fit?.kind === 'judged' ? reading.fit.verdict : null;
    return {
      kind: 'read',
      literal: reading.literal,
      dtype: reading.dtype,
      reason: verdict?.kind === 'refused' ? refusalWords(verdict.refusal) : null,
      ends: starts && verdict?.kind === 'allowed' ? endsOf(verdict.ending) : null,
    };
  });
}

/** One option of an entry: its default, and what it may be set to. */
export interface PreparedOption {
  readonly parameter: string;
  /** The word the option has when it is not set. */
  readonly default: string | null;
  /** The words it may be set to, with why Polars refuses each, or `null`. */
  readonly words: ReadonlyArray<{ readonly word: string; readonly reason: string | null }>;
  /**
   * The word an option is first set to when it is added, as the engine says. `null` where there
   * is none.
   */
  readonly starter: string | null;
  /** Why the option cannot be added, as the engine says: the refusal that stops it. */
  readonly stuck: string | null;
}

/** Prepares the options of an entry by the parameter's name. */
export function prepareOptions(view: OptionsView): ReadonlyMap<string, PreparedOption> {
  const prepared = new Map<string, PreparedOption>();
  for (const option of view.options) {
    const words = option.words.map((word) => ({
      word: word.word,
      reason: word.refusal === null ? null : refusalWords(word.refusal),
    }));
    // The engine says which word the option is first set to, and why it cannot be added where none.
    prepared.set(option.parameter, {
      parameter: option.parameter,
      default: option.default,
      words,
      starter: option.starter,
      stuck: option.stuck === null ? null : refusalWords(option.stuck),
    });
  }
  return prepared;
}

/**
 * Returns the options of `entry` that `namedArguments` sets to a word the engine's option table knows: a
 * Boolean, or a choice. The others are not words of that table, and the table is asked only of
 * these.
 */
export function chosenOptions(
  entry: EntryView,
  namedArguments: readonly NamedArgumentView[],
): ChosenOption[] {
  return entry.parameters.flatMap((parameter) => {
    const held = namedArguments.find((candidate) => candidate.parameter === parameter.name)?.value;
    if (held === undefined) return [];
    if (parameter.kind.kind === 'boolean' && held.kind === 'boolean' && held.value !== null) {
      return [{ parameter: parameter.name, word: String(held.value) }];
    }
    if (parameter.kind.kind === 'choice' && held.kind === 'choice') {
      return [{ parameter: parameter.name, word: held.word }];
    }
    return [];
  });
}
