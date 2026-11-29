// SPDX-License-Identifier: Apache-2.0
// Copied into the selected disposable Sass package; no parser replacement.
import 'package:string_scanner/string_scanner.dart';
bool regenEffectDenied=false;
class RegenEffectDenied implements Exception {}
Never regenDenyEffect(){regenEffectDenied=true;throw RegenEffectDenied();}

typedef Observation = void Function(String operation, String phase, SpanScanner scanner, int before, int after, String value);
Observation? regenObservation;
void regenRecord(String operation,String phase,SpanScanner scanner,int before,[String value='']) {
  regenObservation?.call(operation,phase,scanner,before,scanner.position,value);
}
T regenProduction<T>(SpanScanner scanner,String production,T Function() body) {
  final before=scanner.position;
  regenRecord(production,'enter',scanner,before);
  try {
    final result=body();
    regenRecord(production,'return',scanner,before);
    return result;
  } catch (_) {
    regenRecord(production,'throw',scanner,before);
    rethrow;
  }
}
class RegenSpanScanner extends SpanScanner {
  RegenSpanScanner(super.string,{super.sourceUrl,super.position});
  @override set position(int value) {
    final before=super.position;
    super.position=value;
    regenRecord('scanner.position','return',this,before);
  }
  @override int readChar() {
    final before=position;
    try { final value=super.readChar();regenRecord('scanner.readChar','return',this,before,value.toRadixString(16));return value; }
    catch (_) {regenRecord('scanner.readChar','throw',this,before);rethrow;}
  }
  @override bool scanChar(int character) {
    final before=position;
    final matched=super.scanChar(character);
    regenRecord('scanner.scanChar',matched?'match':'miss',this,before,character.toRadixString(16));
    return matched;
  }
  @override bool scan(Pattern pattern) {
    final before=position;
    final matched=super.scan(pattern);
    regenRecord('scanner.scan',matched?'match':'miss',this,before);
    return matched;
  }
  @override bool matches(Pattern pattern) {
    final before=position;
    final matched=super.matches(pattern);
    regenRecord('scanner.matches',matched?'match':'miss',this,before);
    return matched;
  }
}
