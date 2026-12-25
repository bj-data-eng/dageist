/**
 * @file Which parts of the table in `parts.ts` a step of a document draws. It walks the step as the
 * components do and asks the same functions how each value, line and parameter is drawn, so that an
 * example of the gallery can say what it shows and a test can hold the examples to the table. A
 * part that only a list, a draft or a drag shows is in no document and is not found here.
 */

import type {
  ArgumentView,
  CallView,
  DocumentStepView,
  EntryView,
  ParameterView,
} from '@dageist/host';

import { casesOf } from './cases';
import type { Catalogue } from './catalogue';
import {
  CONDITION_PREDICATES,
  HEAD,
  argumentRule,
  groupedHeadOf,
  stepOptionParameters,
  verbOf,
} from './catalogue';
import { columnsHeld } from './columns';
import type { ConditionLayout } from './conditions';
import { conditionLayoutOf, itemsOf } from './conditions';
import type { OneControl } from './controls';
import { controlOf, methodOptionParameters } from './controls';
import type { ExpressionView } from './doc';
import { expressionOf, listedOf, namedArgumentOf } from './doc';
import { formOf, takesBothForms } from './forms';
import { groupLayoutOf } from './group';
import { namedEntries } from './named';
import type { Part } from './parts';
import { rootFunctionLayoutOf, valuesOf } from './rootFunctions';
import { headParameters, optionRowsOf } from './steps';
import { expressionBodyOf, lineDrawing, valueDrawing } from './words';

/** What a value is one of, where it is one of several, or the slot it is alone in. */
type ValuePlace = 'item' | 'functionItem' | 'slot';

/** What takes one value for each item of another parameter: a step or a function, or a method. */
type EachPart = 'valueForItem' | 'valueForMethodItem';

/** Walks a step and collects the parts it draws. */
class Walk {
  readonly found = new Set<Part>();

  constructor(private readonly catalogue: Catalogue) {}

  private add(...parts: readonly Part[]): void {
    for (const part of parts) this.found.add(part);
  }

  private entryOf(call: CallView): EntryView | null {
    return this.catalogue.entries.get(call.entry) ?? null;
  }

  /** Walks `argument` as the slot of a value draws it. */
  private value(argument: ArgumentView | undefined, place: ValuePlace): void {
    const expression = expressionOf(argument);
    const listed = expression === null ? listedOf(argument) : null;
    const { drawn } = listed === null ? valueDrawing(expression, true) : { drawn: 'word' as const };
    if (place !== 'slot') this.add(place);
    if (drawn === 'expression' && expression !== null) {
      if (place === 'slot') this.add('expressionSlot');
      this.expression(expression);
      return;
    }
    if (place === 'slot') this.add('valueSlot');
    this.add(drawn === 'root' ? 'single' : 'unset');
  }

  /** Walks `expression` as it is written where it stands. */
  private expression(expression: ExpressionView): void {
    const layout = expressionBodyOf(expression);
    this.add(layout.body);
    let before = 0;
    if (layout.body === 'when') {
      ({ before } = layout.layout);
      for (const held of casesOf(layout.layout)) {
        this.add(held.further === null ? 'firstCase' : 'furtherCase');
        this.condition(namedArgumentOf(held.whenCall, CONDITION_PREDICATES));
        this.value(namedArgumentOf(held.thenCall, 'statement'), 'slot');
      }
      this.value(namedArgumentOf(layout.layout.otherwiseCall, 'statement'), 'slot');
    }
    if (layout.body === 'function' && expression.root.kind === 'call') {
      this.rootFunction(expression.root.call);
    }
    for (const method of expression.methods.slice(before)) this.method(method);
  }

  /** Walks a function that is the root of an expression, with what it is given. */
  private rootFunction(call: CallView): void {
    const layout = rootFunctionLayoutOf(this.entryOf(call));
    for (const parameter of layout.required) {
      this.parameter(parameter, namedArgumentOf(call, parameter.name), 'valueForItem');
    }
    for (const list of layout.lists) {
      for (const { parameter, item } of valuesOf(list, call)) {
        const given = namedArgumentOf(call, parameter.name);
        if (item === null) this.value(given, 'slot');
        else this.value(given?.kind === 'list' ? given.items[item] : undefined, 'functionItem');
      }
    }
    this.options(layout.options, call, 'valueForItem');
  }

  /** Walks a method: its first argument, which is one word, and its options. */
  private method(call: CallView): void {
    this.add('method');
    const entry = this.entryOf(call);
    const rule = argumentRule(entry);
    if (rule !== null) {
      this.add('argument');
      const given = namedArgumentOf(call, rule.parameter.name);
      if (rule.parameter.shape.shape === 'many' && given?.kind === 'list') {
        if (given.items.length > 0) this.add('argumentItem');
      }
    }
    this.options(methodOptionParameters(entry), call, 'valueForMethodItem');
  }

  /** Walks the options among `parameters` that `call` gives. */
  private options(parameters: readonly ParameterView[], call: CallView, each: EachPart): void {
    for (const parameter of parameters) {
      const given = namedArgumentOf(call, parameter.name);
      if (given === undefined) continue;
      this.add('option');
      this.parameter(parameter, given, each);
    }
  }

  /** Walks one argument that `control` draws. */
  private one(control: OneControl, argument: ArgumentView | undefined, place: ValuePlace): void {
    if (control.control === 'expression') {
      this.value(argument, place);
    } else if (control.control !== 'none') {
      if (place === 'item') this.add('kindItem');
      this.add('kindValue');
    }
  }

  /** Walks `parameter`, which holds `argument`, by its shape and kind. */
  private parameter(
    parameter: ParameterView,
    argument: ArgumentView | undefined,
    each: EachPart,
  ): void {
    const control = controlOf(parameter);
    switch (control.shape) {
      case 'perItem':
        this.add(each);
        return;
      case 'pairs': {
        if (takesBothForms(parameter)) this.add('dtypesForm');
        if (takesBothForms(parameter) && formOf(argument) === 'one') {
          this.add('kindValue');
          return;
        }
        for (const { key, value } of argument?.kind === 'pairs' ? argument.pairs : []) {
          this.add('entry');
          this.one(control.key, key, 'slot');
          this.one(control.value, value, 'slot');
        }
        return;
      }
      case 'columns':
        if (columnsHeld(argument).length > 0) this.add('column');
        return;
      case 'many':
        for (const item of itemsOf(argument)) this.one(control.each, item, 'item');
        return;
      case 'one':
        this.one(control.one, argument, 'slot');
        return;
      default:
        control satisfies never;
    }
  }

  /** Walks a condition whose list is `list`. */
  private condition(list: ArgumentView | undefined): void {
    if (itemsOf(list).length === 0) return;
    const layout: ConditionLayout = conditionLayoutOf(list);
    this.add('condition');
    if (layout.held === 'group') this.add('soleGroup', 'groupExpression');
    this.lines(layout.lines);
  }

  /** Walks the lines of a condition or of a group. */
  private lines(lines: ArgumentView | undefined): void {
    for (const item of itemsOf(lines)) {
      const expression = expressionOf(item);
      if (expression === null) continue;
      const line = lineDrawing(expression, this.catalogue.comparisons);
      switch (line.drawn) {
        case 'condition':
          this.add('comparisonLine', 'comparison', 'comparedColumn', 'comparisonSign');
          this.value(line.comparisonLine.other, 'slot');
          break;
        case 'group':
          this.add('group', 'groupExpression');
          this.lines(line.group.lines);
          break;
        case 'expression':
          this.add('expressionLine');
          this.expression(expression);
          break;
        default:
          line satisfies never;
      }
    }
  }

  /** Walks the named expressions that `argument` holds. */
  private named(argument: ArgumentView | undefined): void {
    for (const { value } of namedEntries(argument)) {
      this.add('namedExpression', 'expressionName');
      this.value(value, 'slot');
    }
  }

  /** Walks the parameter called `name` of `call`, which the head of a step draws. */
  private head(call: CallView, name: string): void {
    const parameter = this.entryOf(call)?.parameters.find((held) => held.name === name);
    if (parameter !== undefined) {
      this.parameter(parameter, namedArgumentOf(call, name), 'valueForItem');
    }
  }

  /** Walks what the head of `step` draws after its name. */
  private heads(step: DocumentStepView): void {
    const { call } = step;
    const verb = verbOf(call.entry);
    switch (verb) {
      case 'with_columns':
        this.named(namedArgumentOf(call, HEAD.with_columns.named));
        if (namedArgumentOf(call, HEAD.with_columns.exprs) !== undefined) {
          this.add('unnamedColumns');
          this.head(call, HEAD.with_columns.exprs);
        }
        return;
      case 'filter':
        this.condition(namedArgumentOf(call, HEAD.filter.predicates));
        return;
      case 'group_by':
        this.head(call, HEAD.group_by.by);
        this.named(namedArgumentOf(call, HEAD.group_by.named));
        this.grouping(step);
        return;
      case 'join':
      case 'pivot':
        for (const name of Object.values(HEAD[verb])) {
          if (name !== HEAD.join.other && name !== HEAD.pivot.on) this.add('headOption');
          this.head(call, name);
        }
        return;
      case 'sort':
      case 'select':
      case 'rename':
        for (const name of Object.values(HEAD[verb])) this.head(call, name);
        return;
      case null: {
        const entry = this.entryOf(call);
        if (entry === null) return;
        for (const { parameter } of headParameters(entry, call)) {
          if (parameter.name === CONDITION_PREDICATES) {
            this.condition(namedArgumentOf(call, parameter.name));
          } else {
            this.head(call, parameter.name);
          }
        }
        return;
      }
      default:
        verb satisfies never;
    }
  }

  /** Walks the calls that follow the keys of a step that groups. */
  private grouping(step: DocumentStepView): void {
    const { having, finishing } = groupLayoutOf(this.catalogue, step);
    if (having !== null) {
      this.add('having');
      for (const { value } of having.call.arguments) this.condition(value);
    }
    if (finishing === null) return;
    this.add('finishing');
    const { call } = finishing;
    const entry = this.entryOf(call);
    if (entry === null) return;
    const drawn = groupedHeadOf(entry);
    for (const { kind, name } of drawn) {
      if (kind.kind === 'pairs') this.named(namedArgumentOf(call, name));
      else this.head(call, name);
    }
    const names = new Set(drawn.map(({ name }) => name));
    const others = entry.parameters.filter(({ name, offered }) => offered && !names.has(name));
    this.options(others, call, 'valueForItem');
  }

  step(step: DocumentStepView): void {
    this.add('step');
    this.heads(step);
    const entry = this.entryOf(step.call);
    if (entry === null) return;
    const options = stepOptionParameters(this.catalogue, step.call.entry);
    this.options(optionRowsOf(options, entry, step.call), step.call, 'valueForItem');
  }
}

/** Returns the parts that `steps` draw, as the document holds them. */
export function partsShown(
  catalogue: Catalogue,
  steps: readonly DocumentStepView[],
): ReadonlySet<Part> {
  const walk = new Walk(catalogue);
  for (const step of steps) walk.step(step);
  return walk.found;
}
