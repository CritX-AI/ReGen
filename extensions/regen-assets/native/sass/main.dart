// SPDX-License-Identifier: Apache-2.0
// Full Dart VM/JIT only: dart:mirrors is deliberately not an AOT extractor.
import 'dart:collection';
import 'dart:convert';
import 'dart:io';
import 'dart:mirrors';
import 'package:sass/sass.dart' as sass;
import 'package:sass/src/ast/node.dart';
import 'package:sass/src/ast/sass/statement/stylesheet.dart';
import 'package:sass/src/ast/sass/dependency.dart';
import 'package:sass/src/ast/sass/expression/string.dart';
import 'package:sass/src/ast/sass/import/static.dart';
import 'package:sass/src/ast/sass/expression/null.dart';
import 'package:source_span/source_span.dart';
import 'package:sass/src/parse/regen_observe.dart';
import 'package:string_scanner/string_scanner.dart';

class ObservationLimit implements Exception {}
String utf16hex(String text)=>text.codeUnits.map((unit)=>unit.toRadixString(16).padLeft(4,'0')).join();
(String,String) controlText(String text) {
  var unsafe=false;
  for(var i=0;i<text.length;i++){
    var unit=text.codeUnitAt(i);
    if(unit==0)unsafe=true;
    if(unit>=0xd800&&unit<=0xdbff){if(i+1<text.length&&text.codeUnitAt(i+1)>=0xdc00&&text.codeUnitAt(i+1)<=0xdfff){i++;}else{unsafe=true;}}
    else if(unit>=0xdc00&&unit<=0xdfff){unsafe=true;}
  }
  return unsafe?(utf16hex(text),'utf16-code-units-hex'):(text,'text');
}
bool dependencyDenied=false;
class MissingDependency implements Exception {
  final String message;
  MissingDependency(this.message){dependencyDenied=true;}
  @override String toString() => message;
}
class Ledger {
  final int maximum;
  final List<Map<String, Object?>> events = [];
  final List<Map<String,Object?>> imports = [];
  final List<Map<String,Object?>> fragments = [];
  final Set<String> fragmentSpans = {};
  final Map<String, List<int>> offsets = {};
  final Set<Object> active = HashSet.identity();
  final Map<String,String> sources={};
  String? currentSource;
  Ledger(this.maximum);
  void addSource(String path, String source) {
    var map = List<int>.filled(source.length + 1, -1);
    var bytes = 0;
    var index = 0;
    for (var rune in source.runes) {
      map[index] = bytes;
      index += rune > 0xffff ? 2 : 1;
      bytes += utf8.encode(String.fromCharCode(rune)).length;
    }
    map[source.length] = bytes;
    offsets[path] = map;
    sources[path]=source;
  }
  void fragment(FileSpan span, String css, bool importRule) {
    var artifact=span.sourceUrl!.path.replaceFirst('/','');
    var map=offsets[artifact]!;
    var start=map[span.start.offset],end=map[span.end.offset];
    if(fragmentSpans.add('$artifact:$start:$end:$importRule')){
      if(fragments.length>=maximum)throw ObservationLimit();
      var encoded=controlText(css);
      fragments.add({'css':encoded.$1,'css_encoding':encoded.$2,'artifact':artifact,'start':start,'end':end,'import_rule':importRule});
    }
  }
  void emit(String universe, String kind, List<String> path, {FileSpan? span, String value = ''}) {
    if (events.length >= maximum) throw ObservationLimit();
    int? start;
    int? end;
    String? artifact = currentSource;
    if (span != null) {
      artifact = span.sourceUrl?.path.replaceFirst('/', '');
      var map = offsets[artifact];
      if (map == null || span.start.offset < 0 || span.end.offset >= map.length) {
        throw StateError('Unbound parser source span');
      }
      start = map[span.start.offset];
      end = map[span.end.offset];
      if (start < 0 || end < start) throw StateError('Span bisects Unicode scalar');
    }
    if (artifact == null || !offsets.containsKey(artifact)) throw StateError('Unowned native observation');
    var encoded=controlText(value);
    var components=path.map(controlText).toList();
    events.add({'universe': universe, 'kind': kind, 'start': start, 'end': end,
      'path': components.map((part)=>part.$1).toList(), 'path_encodings':components.map((part)=>part.$2).toList(),
      'value': encoded.$1,'value_encoding':encoded.$2, 'artifact': artifact});
  }
  void walk(Object? object, List<String> path, [int depth = 0]) {
    if (depth > 4096) throw ObservationLimit();
    if (object == null || object is String || object is num || object is bool || object is Enum || object is Uri) {
      emit('typed_values', object.runtimeType.toString(), path, value: object.toString());
      return;
    }
    if (object is FileSpan) { emit('syntax', 'source-span', path, span: object); return; }
    if (object is (Object?, Object?)) {
      walk(object.$1, [...path, r'$1'], depth + 1);
      walk(object.$2, [...path, r'$2'], depth + 1);
      return;
    }
    if (object is ({sass.Deprecation? deprecation, FileSpan span, String message})) {
      walk(object.deprecation, [...path, 'deprecation'], depth + 1);
      walk(object.span, [...path, 'span'], depth + 1);
      walk(object.message, [...path, 'message'], depth + 1);
      return;
    }
    if (object is SassDependency && object.url.scheme != 'sass') {
      var artifact = object.urlSpan.sourceUrl!.path.replaceFirst('/', '');
      var map = offsets[artifact]!;
      imports.add({'request':object.url.toString(),'kind':'sass-source-import',
        'start':map[object.urlSpan.start.offset], 'end':map[object.urlSpan.end.offset],
        'artifact':artifact});
    }
    // Reuse the separately selected genuine CSS parser to decode URLs from
    // native-parser classified plain CSS values/imports, never a regex parser.
    if(object is StringExpression && object.text.isPlain)fragment(object.span,'a{x:${object.span.text}}',false);
    if(object is StaticImport && object.url.isPlain)fragment(object.url.span,'@import ${object.url.span.text};',true);
    if (!active.add(object)) throw StateError('Cyclic AST representation');
    try {
      if (object is Map) {
        var entries = object.entries.toList()..sort((a,b) => a.key.toString().compareTo(b.key.toString()));
        for (var entry in entries) {
          walk(entry.key, [...path, 'key', entry.key.toString()], depth + 1);
          walk(entry.value, [...path, 'value', entry.key.toString()], depth + 1);
        }
        return;
      }
      if (object is Iterable) {
        var index = 0;
        for (var value in object) { walk(value, [...path, '${index++}'], depth + 1); }
        return;
      }
      var mirror = reflect(object);
      var type = mirror.type;
      var library = (type.owner as LibraryMirror).uri.toString();
      if (!library.startsWith('package:sass/')) {
        throw StateError('Uninstrumented AST field class $library ${type.simpleName}');
      }
      var kind = '$library#${MirrorSystem.getName(type.simpleName)}';
      var span = object is AstNode ? object.span : null;
      emit('syntax', kind, path, span: span);
      // Static source control universe, not observed runtime branch coverage.
      var name=MirrorSystem.getName(type.simpleName);
      if(name.startsWith('If')||const {'LegacyIfExpression','ElseClause','EachRule','ForRule','WhileRule','ReturnRule','FunctionRule','FunctionExpression','MixinRule','IncludeRule','ContentRule','ContentBlock'}.contains(name))emit('program_branches',kind,path,span:span);
      if(name=='BinaryOperationExpression'){
        var op=(mirror.getField(const Symbol('operator')).reflectee as Enum).name;
        if(op=='and'||op=='or')emit('program_branches',kind,path,span:span);
      }
      if((name=='VariableDeclaration'||name=='ConfiguredVariable')&&mirror.getField(const Symbol('isGuarded')).reflectee==true)emit('program_branches',kind,path,span:span);
      if(name=='Parameter'&&mirror.getField(const Symbol('defaultValue')).reflectee!=null)emit('program_branches',kind,path,span:span);
      if(object is NullExpression)emit('typed_values','sass/null',[...path,'literal-value'],span:object.span,value:'null');
      var fields = <VariableMirror>[];
      ClassMirror? ancestor = type;
      while (ancestor != null) {
        fields.addAll(ancestor.declarations.values.whereType<VariableMirror>().where((f) => !f.isStatic));
        ancestor = ancestor.superclass;
      }
      fields.sort((a,b) => '${MirrorSystem.getName(a.owner!.qualifiedName)}.${MirrorSystem.getName(a.simpleName)}'.compareTo('${MirrorSystem.getName(b.owner!.qualifiedName)}.${MirrorSystem.getName(b.simpleName)}'));
      for (var field in fields) {
        var name = MirrorSystem.getName(field.simpleName);
        walk(mirror.getField(field.simpleName).reflectee, [...path, name], depth + 1);
      }
    } finally { active.remove(object); }
  }
  void observe(String operation,String phase,SpanScanner scanner,int before,int after,String value) {
    final artifact=scanner.sourceUrl?.path.replaceFirst('/','')??currentSource;
    if (artifact==null || artifact!=currentSource) return;
    final map=offsets[artifact];
    if (map==null || before<0 || after<0) throw StateError('Unbound original scanner');
    // Native UTF16/derived-parser transitions remain observed. Only original
    // scalar-aligned positions have a real UTF8 source interval.
    final located=scanner.string==sources[artifact] && before<map.length && after<map.length && map[before]>=0 && map[after]>=0 && after>=before;
    if (events.length>=maximum) throw ObservationLimit();
    events.add({'universe':operation.startsWith('scanner.')?'lexical_trivia':'syntax',
      'kind':'sass/$operation/$phase','artifact':artifact,
      'start':located?map[before]:null,'end':located?map[after]:null,
      'path':[operation,phase,'utf16:$before','utf16:$after'],'path_encodings':const ['text','text','text','text'],'value':value,'value_encoding':'text'});
  }
}
sass.Syntax syntax(String name) => switch(name) {
  'scss' => sass.Syntax.scss, 'sass' => sass.Syntax.sass, 'css' => sass.Syntax.css,
  _ => throw FormatException('Explicit Sass syntax required'),
};
class ManifestImporter extends sass.Importer {
  final Map<String, Map<String, dynamic>> resources;
  final List<Map<String, Object?>> imports = [];
  ManifestImporter(this.resources);
  @override Uri? canonicalize(Uri url) {
    if (url.scheme == 'sass') return null;
    if (url.hasQuery || url.hasFragment || (url.hasScheme && url.scheme != 'regen')) {
      throw MissingDependency('Unauthorized import scheme');
    }
    var resolved = url.hasScheme ? url : (containingUrl ?? Uri.parse('regen:/')).resolveUri(url);
    var path = resolved.path.replaceFirst('/', '');
    if (path.split('/').any((p) => p == '..' || p == '.' || p.isEmpty)) throw MissingDependency('Unsafe import path');
    // Explicit exact logical import aliases are supplied by the host. No cwd,
    // implicit extension/partial/index probing or filesystem package lookup.
    var matches = resources.entries.where((entry) => entry.key == path || (entry.value['aliases'] as List<dynamic>? ?? []).contains(path)).toList();
    if (matches.length != 1) throw MissingDependency('Missing/ambiguous declared import $path');
    var target = matches.single.key;
    imports.add({'request':path, 'kind':'sass-runtime-import', 'start':null, 'end':null, 'target':target,'artifact':containingUrl?.path.replaceFirst('/','')});
    return Uri(scheme:'regen',path:'/$target');
  }
  @override sass.ImporterResult load(Uri url) {
    var resource = resources[url.path.replaceFirst('/', '')];
    if (resource == null) throw MissingDependency('Undeclared resource');
    return sass.ImporterResult(resource['source'] as String, syntax:syntax(resource['syntax'] as String), sourceMapUrl:url);
  }
  @override DateTime modificationTime(Uri url) => DateTime.fromMillisecondsSinceEpoch(0, isUtc:true);
}
class BoundedLogger implements sass.Logger {
  final List<String> diagnostics = [];
  void add(String message) { if (diagnostics.length >= 1024 || message.length > 65536) throw ObservationLimit(); diagnostics.add(message); }
  @override void debug(String message, SourceSpan span) => add(message);
  @override void warn(String message, {FileSpan? span, bool deprecation = false, StackTrace? trace}) => add(message);
}
Future<void> main() async {
  var bytes = <int>[];
  await for (var chunk in stdin) { if (bytes.length + chunk.length > 64*1024*1024) throw ObservationLimit(); bytes.addAll(chunk); }
  var request = jsonDecode(utf8.decode(bytes)) as Map<String,dynamic>;
  var result = <String,Object?>{'format':'regen.asset-native-result/1','disposition':'completed','output':'','output_encoding':'text','events':<Object>[],'imports':<Object>[],'diagnostics':<String>[]};
  var ledger = Ledger(request['maximum_units'] as int);
  var log = BoundedLogger();
  ManifestImporter? activeImporter;
  try {
    if (request['format'] != 'regen.asset-native/1' || !['scss','sass'].contains(request['language']) || request['mode'] != 'stylesheet') throw FormatException('Invalid source profile');
    var source = request['source'] as String;
    var resources = <String,Map<String,dynamic>>{};
    for (var raw in request['resources'] as List<dynamic>) {
      var resource = raw as Map<String,dynamic>;
      var path = resource['path'] as String;
      if (resources.containsKey(path)) throw FormatException('Duplicate resource');
      resources[path] = resource;
    }
    var sourcePath=request['path'] as String;
    if(resources.containsKey(sourcePath))throw MissingDependency('Source path collides with declared resource');
    resources[sourcePath] = {'path':sourcePath,'source':source,'syntax':request['language'],'aliases':<String>[]};
    var paths = resources.keys.toList()..sort();
    // Inventory every supplied source, including unexecuted branch/module bodies.
    for (var path in paths) {
      var resource = resources[path]!;
      var text = resource['source'] as String;
      ledger.addSource(path,text);
      ledger.currentSource=path;
      regenObservation=ledger.observe;
      var tree = Stylesheet.parse(text,syntax(resource['syntax'] as String),url:Uri(scheme:'regen',path:'/$path'),parseSelectors:true);
      ledger.walk(tree,[path,'original-ast']);
      regenObservation=null;
    }
    if (request['transform'] == true) {
      var importer = ManifestImporter(resources);activeImporter=importer;
      var compiled = sass.compileStringToResult(source,syntax:syntax(request['language'] as String),url:Uri(scheme:'regen',path:'/$sourcePath'),importer:importer,importers:[importer],loadPaths:const [],functions:const [],sourceMap:false,charset:true,logger:log,style:request['minify'] == true ? sass.OutputStyle.compressed : sass.OutputStyle.expanded);
      result['output'] = compiled.css;
    }
    regenObservation=null;
  } on ObservationLimit { result['disposition']='limit_exceeded';
  } on MissingDependency catch(error) { result['disposition']='dependency_incomplete';log.add(error.toString());
  } on sass.SassException catch(error) {
    var message = error.toString();
    result['disposition'] = regenEffectDenied ? 'unsupported' : dependencyDenied ? 'dependency_incomplete' : 'invalid_input';
    log.add(message);
  } on FormatException catch(error) { result['disposition']='invalid_input';log.add(error.toString());
  } catch(error) { result['disposition']=regenEffectDenied?'unsupported':dependencyDenied?'dependency_incomplete':'provider_error';log.add(error.toString()); }
  regenObservation=null;
  if(activeImporter!=null)ledger.imports.addAll(activeImporter.imports);
  result['events']=ledger.events;
  for(var requestImport in ledger.imports){var encoded=controlText(requestImport['request'] as String);requestImport['request']=encoded.$1;requestImport['request_encoding']=encoded.$2;}
  var output=controlText(result['output'] as String);result['output']=output.$1;result['output_encoding']=output.$2;
  result['imports']=ledger.imports;
  result['dependency_fragments']=ledger.fragments;
  result['diagnostics']=log.diagnostics.map((message)=>'utf16hex:${utf16hex(message)}').toList();
  // Encode directly to bounded UTF8 chunks, without a whole JSON string and
  // another whole UTF8 output allocation beside the retained native inventory.
  await stdout.addStream(Stream<Object?>.value(result)
      .transform(JsonUtf8Encoder(null, null, 16384)));
}
