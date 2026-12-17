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
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'integer',
      value: readProperty(properties, path, 'value', readInteger),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  float: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'float',
      value: readProperty(properties, path, 'value', readNumber),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  string: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'string',
      value: readProperty(properties, path, 'value', readString),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  boolean: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'boolean',
      value: readProperty(properties, path, 'value', readBoolean),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  list: {
    properties: ['items', 'shown'],
    read: (properties, path) => ({
      kind: 'list',
      items: readProperty(properties, path, 'items', readList(readLiteral)),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
});

const readDefaultArgument: Decode<DefaultArgumentView> = readRecord(
  ['parameter', 'literal'],
  (properties, path) => ({
    parameter: readProperty(properties, path, 'parameter', readString),
    literal: readProperty(properties, path, 'literal', readLiteral),
  }),
);

const readEntryOffer: Decode<EntryOfferView> = readRecord(
  ['entry', 'verdict', 'argument', 'leftOut', 'unsetParameters'],
  (properties, path) => ({
    entry: readProperty(properties, path, 'entry', readString),
    verdict: readProperty(properties, path, 'verdict', readVerdict),
    argument: readProperty(properties, path, 'argument', readNullable(readDefaultArgument)),
    leftOut: readProperty(properties, path, 'leftOut', readNullable(readString)),
    unsetParameters: readProperty(properties, path, 'unsetParameters', readList(readString)),
  }),
);

const readOffers: Decode<OffersView> = readRecord(
  ['insertionPoint', 'entries'],
  (properties, path) => ({
    insertionPoint: readProperty(properties, path, 'insertionPoint', readInsertionPoint),
    entries: readProperty(properties, path, 'entries', readList(readEntryOffer)),
  }),
);

const readWrapOffer: Decode<WrapOfferView> = readRecord(
  ['entry', 'verdict'],
  (properties, path) => ({
    entry: readProperty(properties, path, 'entry', readString),
    verdict: readProperty(properties, path, 'verdict', readVerdict),
  }),
);

const readWraps: Decode<WrapsView> = readRecord(
  ['insertionPoint', 'entries'],
  (properties, path) => ({
    insertionPoint: readProperty(properties, path, 'insertionPoint', readInsertionPoint),
    entries: readProperty(properties, path, 'entries', readList(readWrapOffer)),
  }),
);

const readFit: Decode<FitView> = readTagged<FitView>('kind', {
  judged: {
    properties: ['dtype', 'verdict'],
    read: (properties, path) => ({
      kind: 'judged',
      dtype: readProperty(properties, path, 'dtype', readString),
      verdict: readProperty(properties, path, 'verdict', readVerdict),
    }),
  },
  unjudged: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'unjudged',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readFits: Decode<FitsView> = readRecord(['fits'], (properties, path) => ({
  fits: readProperty(properties, path, 'fits', readList(readFit)),
}));

const readReading: Decode<ReadingView> = readTagged<ReadingView>('kind', {
  read: {
    properties: ['literal', 'dtype', 'fit'],
    read: (properties, path) => ({
      kind: 'read',
      literal: readProperty(properties, path, 'literal', readLiteral),
      dtype: readProperty(properties, path, 'dtype', readNullable(readString)),
      fit: readProperty(properties, path, 'fit', readNullable(readFit)),
    }),
  },
  unread: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'unread',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readReadings: Decode<ReadingsView> = readRecord(['readings'], (properties, path) => ({
  readings: readProperty(properties, path, 'readings', readList(readReading)),
}));

const readOptionWord: Decode<OptionWordView> = readRecord(
  ['word', 'refusal'],
  (properties, path) => ({
    word: readProperty(properties, path, 'word', readString),
    refusal: readProperty(properties, path, 'refusal', readNullable(readRefusal)),
  }),
);

const readOption: Decode<OptionView> = readRecord(
  ['parameter', 'default', 'starter', 'stuck', 'words'],
  (properties, path) => ({
    parameter: readProperty(properties, path, 'parameter', readString),
    default: readProperty(properties, path, 'default', readNullable(readString)),
    starter: readProperty(properties, path, 'starter', readNullable(readString)),
    stuck: readProperty(properties, path, 'stuck', readNullable(readRefusal)),
    words: readProperty(properties, path, 'words', readList(readOptionWord)),
  }),
);

const readOptions: Decode<OptionsView> = readRecord(['options'], (properties, path) => ({
  options: readProperty(properties, path, 'options', readList(readOption)),
}));

const readStepEntry: Decode<StepEntryView> = readRecord(['entry'], (properties, path) => ({
  entry: readProperty(properties, path, 'entry', readString),
}));

const readStepEntries: Decode<StepEntriesView> = readRecord(['entries'], (properties, path) => ({
  entries: readProperty(properties, path, 'entries', readList(readStepEntry)),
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
