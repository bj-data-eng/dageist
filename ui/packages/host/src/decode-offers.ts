/**
 * @file Reads what the host answers of the offers commands: the calls that may stand at a position,
 * the functions that may hold the expression so far, which candidates fit a slot, and what the
 * options of an entry may be set to. See `OffersView`, `FitsView` and `OptionsView` in the
 * contract.
 */

import type {
  DefaultArgumentView,
  EntryOfferView,
  FitView,
  FitsView,
  LiteralView,
  OffersView,
  OptionView,
  OptionWordView,
  OptionsView,
  ReadingView,
  ReadingsView,
  StepEntryView,
  StepEntriesView,
  WrapOfferView,
  WrapsView,
} from './contract';
import type { Decode } from './decode';
import {
  ROOT,
  readBoolean,
  readProperty,
  readInteger,
  readList,
  readNullable,
  readNumber,
  readRecord,
  readString,
  readTagged,
} from './decode';
import { readInsertionPoint, readRefusal, readVerdict } from './decode-run';

const readLiteral: Decode<LiteralView> = readTagged<LiteralView>('kind', {
  integer: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'integer',
      value: readProperty(fields, path, 'value', readInteger),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  float: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'float',
      value: readProperty(fields, path, 'value', readNumber),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  string: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'string',
      value: readProperty(fields, path, 'value', readString),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  boolean: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'boolean',
      value: readProperty(fields, path, 'value', readBoolean),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  list: {
    fields: ['items', 'shown'],
    read: (fields, path) => ({
      kind: 'list',
      items: readProperty(fields, path, 'items', readList(readLiteral)),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
});

const readDefaultArgument: Decode<DefaultArgumentView> = readRecord(
  ['parameter', 'literal'],
  (fields, path) => ({
    parameter: readProperty(fields, path, 'parameter', readString),
    literal: readProperty(fields, path, 'literal', readLiteral),
  }),
);

const readEntryOffer: Decode<EntryOfferView> = readRecord(
  ['entry', 'verdict', 'argument', 'leftOut', 'unsetParameters'],
  (fields, path) => ({
    entry: readProperty(fields, path, 'entry', readString),
    verdict: readProperty(fields, path, 'verdict', readVerdict),
    argument: readProperty(fields, path, 'argument', readNullable(readDefaultArgument)),
    leftOut: readProperty(fields, path, 'leftOut', readNullable(readString)),
    unsetParameters: readProperty(fields, path, 'unsetParameters', readList(readString)),
  }),
);

const readOffers: Decode<OffersView> = readRecord(
  ['insertionPoint', 'entries'],
  (fields, path) => ({
    insertionPoint: readProperty(fields, path, 'insertionPoint', readInsertionPoint),
    entries: readProperty(fields, path, 'entries', readList(readEntryOffer)),
  }),
);

const readWrapOffer: Decode<WrapOfferView> = readRecord(['entry', 'verdict'], (fields, path) => ({
  entry: readProperty(fields, path, 'entry', readString),
  verdict: readProperty(fields, path, 'verdict', readVerdict),
}));

const readWraps: Decode<WrapsView> = readRecord(['insertionPoint', 'entries'], (fields, path) => ({
  insertionPoint: readProperty(fields, path, 'insertionPoint', readInsertionPoint),
  entries: readProperty(fields, path, 'entries', readList(readWrapOffer)),
}));

const readFit: Decode<FitView> = readTagged<FitView>('kind', {
  judged: {
    fields: ['dtype', 'verdict'],
    read: (fields, path) => ({
      kind: 'judged',
      dtype: readProperty(fields, path, 'dtype', readString),
      verdict: readProperty(fields, path, 'verdict', readVerdict),
    }),
  },
  unjudged: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'unjudged',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
});

const readFits: Decode<FitsView> = readRecord(['fits'], (fields, path) => ({
  fits: readProperty(fields, path, 'fits', readList(readFit)),
}));

const readReading: Decode<ReadingView> = readTagged<ReadingView>('kind', {
  read: {
    fields: ['literal', 'dtype', 'fit'],
    read: (fields, path) => ({
      kind: 'read',
      literal: readProperty(fields, path, 'literal', readLiteral),
      dtype: readProperty(fields, path, 'dtype', readNullable(readString)),
      fit: readProperty(fields, path, 'fit', readNullable(readFit)),
    }),
  },
  unread: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'unread',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
});

const readReadings: Decode<ReadingsView> = readRecord(['readings'], (fields, path) => ({
  readings: readProperty(fields, path, 'readings', readList(readReading)),
}));

const readOptionWord: Decode<OptionWordView> = readRecord(['word', 'refusal'], (fields, path) => ({
  word: readProperty(fields, path, 'word', readString),
  refusal: readProperty(fields, path, 'refusal', readNullable(readRefusal)),
}));

const readOption: Decode<OptionView> = readRecord(
  ['parameter', 'default', 'starter', 'stuck', 'words'],
  (fields, path) => ({
    parameter: readProperty(fields, path, 'parameter', readString),
    default: readProperty(fields, path, 'default', readNullable(readString)),
    starter: readProperty(fields, path, 'starter', readNullable(readString)),
    stuck: readProperty(fields, path, 'stuck', readNullable(readRefusal)),
    words: readProperty(fields, path, 'words', readList(readOptionWord)),
  }),
);

const readOptions: Decode<OptionsView> = readRecord(['options'], (fields, path) => ({
  options: readProperty(fields, path, 'options', readList(readOption)),
}));

const readStepEntry: Decode<StepEntryView> = readRecord(['entry'], (fields, path) => ({
  entry: readProperty(fields, path, 'entry', readString),
}));

const readStepEntries: Decode<StepEntriesView> = readRecord(['entries'], (fields, path) => ({
  entries: readProperty(fields, path, 'entries', readList(readStepEntry)),
}));

/**
 * Reads what the host's `offers_at` command sent.
 *
 * @throws {DecodeError} When it is not the offers at a position, saying where and why.
 */
export function decodeOffers(value: unknown): OffersView {
  return readOffers(value, ROOT);
}

/**
 * Reads what the host's `wraps_at` command sent.
 *
 * @throws {DecodeError} When it is not the functions that may hold an expression, saying where and
 * why.
 */
export function decodeWraps(value: unknown): WrapsView {
  return readWraps(value, ROOT);
}

/**
 * Reads what the host's `candidate_fits` command sent.
 *
 * @throws {DecodeError} When it is not the fits of candidates, saying where and why.
 */
export function decodeFits(value: unknown): FitsView {
  return readFits(value, ROOT);
}

/**
 * Reads what the host's `read_literal` command sent.
 *
 * @throws {DecodeError} When it is not the parsings of a typed string, saying where and why.
 */
export function decodeReadings(value: unknown): ReadingsView {
  return readReadings(value, ROOT);
}

/**
 * Reads what the host's `option_offers` command sent.
 *
 * @throws {DecodeError} When it is not the options of an entry, saying where and why.
 */
export function decodeOptions(value: unknown): OptionsView {
  return readOptions(value, ROOT);
}

/**
 * Reads what the host's `step_entries` command sent.
 *
 * @throws {DecodeError} When it is not the entries of the steps that can be added, saying where and
 * why.
 */
export function decodeStepEntries(value: unknown): StepEntriesView {
  return readStepEntries(value, ROOT);
}
