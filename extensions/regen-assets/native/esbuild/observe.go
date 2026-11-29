// SPDX-License-Identifier: Apache-2.0
// Installed as internal/regen_observe/observe.go in a disposable pinned source tree.
package regen_observe

import (
 "reflect"
 "sort"
 "strconv"
 "encoding/hex"
 "unicode/utf8"
 "strings"
 "github.com/evanw/esbuild/internal/js_ast"
 "github.com/evanw/esbuild/internal/helpers"
 "github.com/evanw/esbuild/internal/logger"
 "github.com/evanw/esbuild/internal/ast"
 "github.com/evanw/esbuild/internal/css_ast"
 "github.com/evanw/esbuild/internal/css_lexer"
)

type Event struct {
 Universe string `json:"universe"`
 Kind string `json:"kind"`
 Start *int `json:"start"`
 End *int `json:"end"`
 Path []string `json:"path"`
 Value string `json:"value"`
 Artifact string `json:"artifact"`
 ValueEncoding string `json:"value_encoding"`
 PathEncodings []string `json:"path_encodings"`
}
var Events []Event
var Enabled bool
var Maximum int
var Source logger.Source
type LimitPanic struct { Reason string }
type Import struct {
 Request string `json:"request"`
 RequestEncoding string `json:"request_encoding"`
 Kind string `json:"kind"`
 Start *int `json:"start"`
 End *int `json:"end"`
 Artifact string `json:"artifact"`
}
var Imports []Import
func ImportRange(request,kind string,start,end int)Import{value,encoding:=ControlText(request);return Import{Request:value,RequestEncoding:encoding,Kind:kind,Start:&start,End:&end,Artifact:Source.PrettyPaths.Rel}}
func add(e Event) {
 if !Enabled { return }
 if len(Events) >= Maximum { panic(LimitPanic{"regen observation unit limit"}) }
 e.Artifact=Source.PrettyPaths.Rel
 e.Value,e.ValueEncoding=ControlText(e.Value)
 e.PathEncodings=make([]string,len(e.Path))
 for n,part:=range e.Path { e.Path[n],e.PathEncodings[n]=ControlText(part) }
 Events = append(Events, e)
}
func Range(universe, kind string, start, end int) {
 if !Enabled { return }
 if start < 0 || end < start { panic("regen invalid parser range") }
 add(Event{Universe:universe, Kind:kind, Start:&start, End:&end, Path:[]string{kind}})
}
func Token(kind int,start,end int) { Range("lexical_trivia","css/token-"+strconv.Itoa(kind),start,end) }
func JSToken(operation string,previous,kind,start,end int) {
 Range("lexical_trivia",operation,start,end)
 Range("lexical_trivia","js/token-"+strconv.Itoa(kind),start,end)
 add(Event{Universe:"syntax",Kind:"js/token-transition",Start:&start,End:&end,Path:[]string{operation,strconv.Itoa(previous),strconv.Itoa(kind)}})
}
func ControlText(value string)(string,string){
 if utf8.ValidString(value)&&!strings.ContainsRune(value,0){return value,"text"}
 return hex.EncodeToString([]byte(value)),"utf8-bytes-hex"
}
func Production(kind string, start, end int) {
 if start < 0 || end < start { add(Event{Universe:"syntax",Kind:kind,Path:[]string{kind,"speculative-no-contiguous-span"}}); return }
 Range("syntax", kind, start, end)
}
// A snapshot is taken before JS visitation mutates/discards the original tree.
// Reflection visits the pinned AST representation, not a source re-parser.
func Snapshot(value interface{}) {
 if !Enabled { return }
 seen := map[uintptr]bool{}
 var walk func(reflect.Value, []string, int)
 walk = func(v reflect.Value, path []string, depth int) {
  if !Enabled || !v.IsValid() { return }
  if depth > 4096 { panic(LimitPanic{"regen AST field traversal depth limit"}) }
  if v.Kind() == reflect.Interface { if !v.IsNil() { walk(v.Elem(),path,depth+1) }; return }
  if v.Kind() == reflect.Ptr {
   if v.IsNil() { return }; address:=v.Pointer()
   if seen[address] { panic("regen cyclic AST representation") }; seen[address]=true
   walk(v.Elem(),path,depth+1); delete(seen,address); return
  }
  switch v.Kind() {
  case reflect.Struct:
   t:=v.Type()
   // logger/source objects are identity metadata, not AST children.
   if t.PkgPath()=="github.com/evanw/esbuild/internal/logger" { return }
   kind:=t.PkgPath()+"."+t.Name()
   if t.PkgPath()=="github.com/evanw/esbuild/internal/ast" && t.Name()=="ImportRecord" {
    r:=v.FieldByName("Range"); start:=int(r.FieldByName("Loc").FieldByName("Start").Int())
    Imports=append(Imports,ImportRange(v.FieldByName("Path").FieldByName("Text").String(),"original-source-import",start,start+int(r.FieldByName("Len").Int())))
   }
   if t.PkgPath()=="github.com/evanw/esbuild/internal/js_ast" && t.Name()=="EImportCall" {
    data:=v.FieldByName("Expr").FieldByName("Data")
    if data.IsNil() || data.Elem().Type().String()!="*js_ast.EString" {
     Imports=append(Imports,Import{Request:"@dynamic",Kind:"unresolved-dynamic-import"})
    }else{
     call:=v.Addr().Interface().(*js_ast.EImportCall)
     literal:=call.Expr.Data.(*js_ast.EString);span:=Source.RangeOfString(call.Expr.Loc)
     Imports=append(Imports,ImportRange(helpers.UTF16ToString(literal.Value),"original-source-dynamic-literal",int(span.Loc.Start),int(span.End())))
    }
   }
   add(Event{Universe:"syntax",Kind:kind,Path:path})
   if t.PkgPath()=="github.com/evanw/esbuild/internal/js_ast" && sourceControl(v) {
    add(Event{Universe:"program_branches",Kind:kind,Path:path})
   }
   if t.PkgPath()=="github.com/evanw/esbuild/internal/css_ast"&&cssControl(v){add(Event{Universe:"program_branches",Kind:kind,Path:path})}
   if t.PkgPath()=="github.com/evanw/esbuild/internal/js_ast"&&(t.Name()=="ENull"||t.Name()=="EUndefined"){
    value:="null";if t.Name()=="EUndefined"{value="undefined"}
    add(Event{Universe:"typed_values",Kind:kind,Path:append(append([]string{},path...),"literal-value"),Value:value})
   }
   for i:=0;i<v.NumField();i++ {
    field:=t.Field(i)
    // Parent edges are represented by the enclosing Children occurrence path;
    // following them would walk a cyclic graph instead of the native scope tree.
    if t.PkgPath()=="github.com/evanw/esbuild/internal/js_ast"&&t.Name()=="Scope"&&field.Name=="Parent"{continue}
    if t.PkgPath()=="github.com/evanw/esbuild/internal/css_ast"&&t.Name()=="RUnknownAt"&&field.Name=="RegenRaw"{continue}
    next:=append(append([]string{},path...),field.Name)
    walk(v.Field(i),next,depth+1)
   }
  case reflect.Slice,reflect.Array:
   for i:=0;i<v.Len();i++ { walk(v.Index(i),append(append([]string{},path...),strconv.Itoa(i)),depth+1) }
  case reflect.Map:
   type entry struct{ key reflect.Value; text string };keys:=make([]entry,0,v.Len())
   for _,key:=range v.MapKeys(){keys=append(keys,entry{key,keyText(key)})}
   sort.Slice(keys,func(i,j int)bool{return keys[i].text<keys[j].text})
   for _,key:=range keys {
    base:=append(append([]string{},path...),key.text)
    walk(key.key,append(append([]string{},base...),"key"),depth+1)
    walk(v.MapIndex(key.key),append(base,"value"),depth+1)
   }
  case reflect.String:
   add(Event{Universe:"typed_values",Kind:v.Type().String(),Path:path,Value:v.String()})
  case reflect.Bool:
   add(Event{Universe:"typed_values",Kind:v.Type().String(),Path:path,Value:strconv.FormatBool(v.Bool())})
  case reflect.Int,reflect.Int8,reflect.Int16,reflect.Int32,reflect.Int64:
   add(Event{Universe:"typed_values",Kind:v.Type().String(),Path:path,Value:strconv.FormatInt(v.Int(),10)})
  case reflect.Uint,reflect.Uint8,reflect.Uint16,reflect.Uint32,reflect.Uint64:
   add(Event{Universe:"typed_values",Kind:v.Type().String(),Path:path,Value:strconv.FormatUint(v.Uint(),10)})
  case reflect.Float32,reflect.Float64:
   add(Event{Universe:"typed_values",Kind:v.Type().String(),Path:path,Value:strconv.FormatFloat(v.Float(),'g',-1,64)})
  case reflect.Invalid:
  default: panic("regen unhandled AST field kind: "+v.Type().String())
  }
 }
 walk(reflect.ValueOf(value),[]string{"original-ast"},0)
}
func keyText(v reflect.Value)string{var text strings.Builder;appendKey(&text,v);return text.String()}
func appendKey(text *strings.Builder,v reflect.Value){
 text.WriteString(v.Type().String());text.WriteByte(':')
 switch v.Kind(){
 case reflect.String:text.WriteString(strconv.Quote(v.String()))
 case reflect.Bool:text.WriteString(strconv.FormatBool(v.Bool()))
 case reflect.Int,reflect.Int8,reflect.Int16,reflect.Int32,reflect.Int64:text.WriteString(strconv.FormatInt(v.Int(),10))
 case reflect.Uint,reflect.Uint8,reflect.Uint16,reflect.Uint32,reflect.Uint64:text.WriteString(strconv.FormatUint(v.Uint(),10))
 case reflect.Struct:
  text.WriteByte('{');for i:=0;i<v.NumField();i++{appendKey(text,v.Field(i));text.WriteByte(';')};text.WriteByte('}')
 case reflect.Array:
  text.WriteByte('[');for i:=0;i<v.Len();i++{appendKey(text,v.Index(i));text.WriteByte(';')};text.WriteByte(']')
 default:panic("regen noncanonical AST map key: "+v.Type().String())
 }
}
func sourceControl(v reflect.Value)bool{
 switch v.Type().Name(){
 case "SIf","SFor","SForIn","SForOf","SWhile","SDoWhile","SSwitch","STry","Case","Catch","Finally","SReturn","SThrow","SBreak","SContinue","SFunction","EFunction","EArrow","EIf","EAwait","EYield":return true
 case "EBinary":return js_ast.OpCode(v.FieldByName("Op").Uint()).IsShortCircuit()
 }
 if field:=v.FieldByName("OptionalChain");field.IsValid()&&field.Uint()!=uint64(js_ast.OptionalChainNone){return true}
 if field:=v.FieldByName("DefaultValueOrNil");field.IsValid()&&field.Kind()==reflect.Struct{
  if data:=field.FieldByName("Data");data.IsValid()&&!data.IsNil(){return true}
 }
 return false
}
func cssControl(v reflect.Value)bool{
 switch v.Type().Name(){
 case "RAtMedia","RAtScope","RAtLayer","ImportConditions","RAtKeyframes","KeyframeBlock","RSelector","ComplexSelector","SSPseudoClassWithSelectorList","RUnknownAt":return true
 case "RKnownAt":
  token:=v.FieldByName("AtToken").String()
  return strings.EqualFold(token,"supports")||strings.EqualFold(token,"container")||strings.EqualFold(token,"document")||strings.EqualFold(token,"starting-style")
 }
 return false
}

// This profile observes the original native AST before visitation can discard
// inactive rules. It is deliberately separate from generic asset admission.
var ControlCSS bool
var ControlComplete bool
var ControlRanges map[int]int
func ControlAtRule(start,end int){
 if len(ControlRanges)>=Maximum{panic(LimitPanic{"control CSS rule population"})}
 ControlRanges[start]=end
}
func controlEvent(kind string,start,end int,path []string,value string){
 if start<0||end<start||end>len(Source.Contents){panic("control CSS native span")}
 if !utf8.ValidString(value)||strings.ContainsRune(value,0){controlUnsupported("non-control-text observation")}
 if kind=="dependency"&&(value==""||len(value)>512){controlUnsupported("dependency request bound")}
 for _,part:=range path{if !utf8.ValidString(part)||strings.ContainsRune(part,0){controlUnsupported("non-control-text observation path")}}
 add(Event{Universe:"syntax",Kind:"control-css/"+kind,Start:&start,End:&end,Path:path,Value:value})
}
type ControlUnsupported struct { Reason string }
func controlUnsupported(reason string){panic(ControlUnsupported{"unsupported control CSS: "+reason})}
func ObserveControlCSS(rules []css_ast.Rule,records []ast.ImportRecord){
 if !ControlCSS{return}
 // Record indexes are the parser's identity, never decoded-text matching.
 if len(records)>Maximum{panic(LimitPanic{"control CSS import population"})}
 used:=make([]bool,len(records));font:=make(map[uint32]string);faces:=0;visited:=0
 var tokens func([]css_ast.Token,int)
 tokens=func(values []css_ast.Token,depth int){
  if depth>256{panic(LimitPanic{"control CSS token depth"})}
  for _,t:=range values{
   visited++;if visited>Maximum{panic(LimitPanic{"control CSS token population"})}
   if t.Kind==css_lexer.TFunction{
    switch strings.ToLower(t.Text){
    case "local","var","env","attr","url","src","image","image-set","-webkit-image-set","paint","element","-moz-element":controlUnsupported("ambient, dynamic or unextracted resource function "+t.Text)
    }
   }
   if t.Kind==css_lexer.TURL{
    i:=t.PayloadIndex;if int(i)>=len(records){panic("control CSS URL record index")}
    r:=records[i];kind:="url";face:="";if f,ok:=font[i];ok{kind="font";face=f}
    controlEvent("dependency",int(r.Range.Loc.Start),int(r.Range.End()),[]string{kind,face},r.Path.Text);used[i]=true
   }
   if t.Children!=nil{tokens(*t.Children,depth+1)}
  }
 }
 singleton:=func(values []css_ast.Token)string{
  if len(values)!=1||values[0].Children!=nil{controlUnsupported("non-singleton font descriptor")}
  t:=values[0];if t.Kind!=css_lexer.TIdent&&t.Kind!=css_lexer.TString&&t.Kind!=css_lexer.TNumber&&t.Kind!=css_lexer.TPercentage{controlUnsupported("font descriptor token")}
  return t.Text
 }
 face:=func(rule css_ast.Rule,r *css_ast.RKnownAt){
  index:=strconv.Itoa(faces);faces++;if faces>256{panic(LimitPanic{"control CSS font faces"})}
  family:="";style:="normal";weight:="400";stretch:="100%";seen:=map[string]bool{};hasSrc:=false
  for _,child:=range r.Rules{
   d,ok:=child.Data.(*css_ast.RDeclaration);if !ok{controlUnsupported("non-declaration font face")}
   key:=strings.ToLower(d.KeyText);if seen[key]||d.Important{controlUnsupported("duplicate or important font descriptor")};seen[key]=true
   switch key{
   case "font-family":
    family=singleton(d.Value);if d.Value[0].Kind!=css_lexer.TIdent&&d.Value[0].Kind!=css_lexer.TString{controlUnsupported("font family token")}
    if family==""||len(family)>128{controlUnsupported("font family bound")}
    if d.Value[0].Kind==css_lexer.TIdent{switch strings.ToLower(family){case "inherit","initial","unset","revert","revert-layer","serif","sans-serif","monospace","cursive","fantasy","system-ui":controlUnsupported("ambient or CSS-wide font family")}}
   case "font-style":
    style=strings.ToLower(singleton(d.Value));if d.Value[0].Kind!=css_lexer.TIdent||(style!="normal"&&style!="italic"&&style!="oblique"){controlUnsupported("font style")}
   case "font-weight":
    weight=strings.ToLower(singleton(d.Value));if d.Value[0].Kind!=css_lexer.TIdent&&d.Value[0].Kind!=css_lexer.TNumber{controlUnsupported("font weight token")}
    if weight=="normal"{weight="400"};if weight=="bold"{weight="700"};n,e:=strconv.Atoi(weight);if e!=nil||n<1||n>1000{controlUnsupported("font weight range")}
   case "font-stretch":
    stretch=strings.ToLower(singleton(d.Value));if d.Value[0].Kind!=css_lexer.TIdent&&d.Value[0].Kind!=css_lexer.TPercentage{controlUnsupported("font stretch token")}
    if stretch=="normal"{stretch="100%"};n,e:=strconv.Atoi(strings.TrimSuffix(stretch,"%"));if e!=nil||!strings.HasSuffix(stretch,"%")||n<50||n>200{controlUnsupported("font stretch range")}
   case "src":
    // A finite sequence of URL [format(string)] alternatives only. No local,
    // tech, variable substitution or unobserved ambient fallback.
    expectURL:=true
    for i:=0;i<len(d.Value);i++{
     t:=d.Value[i]
     if expectURL{
      if t.Kind!=css_lexer.TURL{controlUnsupported("font source must be explicit URL")}
      font[t.PayloadIndex]=index;hasSrc=true;expectURL=false
      if i+1<len(d.Value)&&d.Value[i+1].Kind==css_lexer.TFunction&&strings.EqualFold(d.Value[i+1].Text,"format"){
       i++;f:=d.Value[i];if f.Children==nil||len(*f.Children)!=1{controlUnsupported("font format")}
       v:=(*f.Children)[0];if (v.Kind!=css_lexer.TString&&v.Kind!=css_lexer.TIdent)||(v.Text!="woff"&&v.Text!="woff2"){controlUnsupported("font format")}
      }
     }else{if t.Kind!=css_lexer.TComma{controlUnsupported("font source alternative")};expectURL=true}
    }
    if expectURL{controlUnsupported("empty font source alternative")}
   case "font-display","unicode-range","font-feature-settings","font-variation-settings","size-adjust","ascent-override","descent-override","line-gap-override": // Exact full rule bytes remain available for CSSOM reconciliation.
   default:controlUnsupported("unknown font descriptor "+key)
   }
  }
  if family==""||!hasSrc{controlUnsupported("font family/source absent")}
  controlEvent("font-face",int(rule.Loc.Start),int(r.CloseBraceLoc.Start)+1,[]string{index,family,style,weight,strings.TrimSuffix(stretch,"%")},"")
 }
 // Reflect only to enumerate the actual pinned representation exhaustively.
 // Each Token/Rule is handled once; all native child fields are traversed.
 var walk func(reflect.Value,int)
 walk=func(v reflect.Value,depth int){
  if depth>256{panic(LimitPanic{"control CSS AST depth"})}
  if !v.IsValid(){return};if v.Kind()==reflect.Interface||v.Kind()==reflect.Ptr{if !v.IsNil(){walk(v.Elem(),depth+1)};return}
  if v.CanInterface(){
   if ts,ok:=v.Interface().([]css_ast.Token);ok{tokens(ts,depth);return}
   if rule,ok:=v.Interface().(css_ast.Rule);ok{
    switch r:=rule.Data.(type){
    case *css_ast.RUnknownAt,*css_ast.RBadDeclaration:controlUnsupported("opaque or recovered rule")
    case *css_ast.RAtCharset:if !strings.EqualFold(r.Encoding,"utf-8"){controlUnsupported("non-UTF8 charset")}
    case *css_ast.RAtImport:
     i:=r.ImportRecordIndex;if int(i)>=len(records){panic("control CSS import index")};record:=records[i];used[i]=true
     end,ok:=ControlRanges[int(rule.Loc.Start)];if !ok{controlUnsupported("import rule extent absent")}
     controlEvent("dependency",int(record.Range.Loc.Start),int(record.Range.End()),[]string{"import",""},record.Path.Text)
     // The original exact rule includes layer/supports/media, not a
     // normalized guess. Consumers borrow this bounded source span.
     controlEvent("import-rule",int(rule.Loc.Start),end,[]string{strconv.Itoa(int(record.Range.Loc.Start))},"")
    case *css_ast.RKnownAt:if strings.EqualFold(r.AtToken,"font-face"){face(rule,r)}
    }
   }
  }
  switch v.Kind(){
  case reflect.Struct:
   if v.Type().PkgPath()=="github.com/evanw/esbuild/internal/logger"{return}
   for i:=0;i<v.NumField();i++{walk(v.Field(i),depth+1)}
  case reflect.Slice,reflect.Array:for i:=0;i<v.Len();i++{walk(v.Index(i),depth+1)}
  }
 }
 walk(reflect.ValueOf(rules),0)
 for _,ok:=range used{if !ok{controlUnsupported("unrepresented native dependency record")}}
 controlEvent("complete",0,len(Source.Contents),[]string{"trusted-control-stylesheet/1"},"")
 ControlComplete=true
}
