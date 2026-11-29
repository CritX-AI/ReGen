// SPDX-License-Identifier: Apache-2.0
// Installed as cmd/regen-assets/main.go inside the instrumented esbuild module.
// This private child protocol is not the public ReGen adapter transport.
package main
import (
 "encoding/json"
 "fmt"
 "io"
 "os"
 "strconv"
 "github.com/evanw/esbuild/internal/ast"
 "github.com/evanw/esbuild/internal/config"
 "github.com/evanw/esbuild/internal/css_parser"
 "github.com/evanw/esbuild/internal/js_ast"
 "github.com/evanw/esbuild/internal/js_parser"
 "github.com/evanw/esbuild/internal/logger"
 observe "github.com/evanw/esbuild/internal/regen_observe"
 "github.com/evanw/esbuild/pkg/api"
)
type Request struct {
 Format string `json:"format"`
 Language string `json:"language"`
 Mode string `json:"mode"`
 Path string `json:"path"`
 Source string `json:"source"`
 Transform bool `json:"transform"`
 Minify bool `json:"minify"`
 Maximum int `json:"maximum_units"`
 Resources []Resource `json:"resources"`
}
type Resource struct { Path string `json:"path"`; Source string `json:"source"`; Syntax string `json:"syntax"`; Mode string `json:"mode"`; Aliases []string `json:"aliases"` }
type Import = observe.Import
type Response struct {
 Format string `json:"format"`
 Disposition string `json:"disposition"`
 Output string `json:"output"`
 OutputEncoding string `json:"output_encoding"`
 Events []observe.Event `json:"events"`
 Imports []Import `json:"imports"`
 DependencyFragments []interface{} `json:"dependency_fragments"`
 Diagnostics []string `json:"diagnostics"`
}
func evaluate(r Request) (result Response) {
 result=Response{Format:"regen.asset-native-result/1",Disposition:"completed",OutputEncoding:"text",Events:[]observe.Event{},Imports:[]Import{},Diagnostics:[]string{},DependencyFragments:[]interface{}{}}
 observe.Events=[]observe.Event{}; observe.Imports=[]observe.Import{}; observe.ControlCSS=r.Language=="css"&&r.Mode=="trusted-control-stylesheet/1";observe.ControlComplete=false;observe.ControlRanges=nil;if observe.ControlCSS{observe.ControlRanges=map[int]int{}}
 defer func(){ if e:=recover();e!=nil { result.Disposition="provider_error";if _,ok:=e.(observe.LimitPanic);ok{result.Disposition="limit_exceeded"};if _,ok:=e.(observe.ControlUnsupported);ok{result.Disposition="unsupported"}; result.Diagnostics=append(result.Diagnostics,fmt.Sprint(e));result.Output="" }; result.Events=observe.Events;result.Imports=append(result.Imports,observe.Imports...);for n:=range result.Imports{result.Imports[n].Artifact=r.Path; if result.Imports[n].RequestEncoding==""{result.Imports[n].Request,result.Imports[n].RequestEncoding=observe.ControlText(result.Imports[n].Request)}};result.Output,result.OutputEncoding=observe.ControlText(result.Output);for n,message:=range result.Diagnostics{result.Diagnostics[n]="utf8hex:"+fmt.Sprintf("%x",[]byte(message))};observe.Enabled=false }()
 if r.Format!="regen.asset-native/1"||r.Maximum<1||r.Maximum>1000000 { result.Disposition="invalid_input";return }
 observe.Events=[]observe.Event{};observe.Maximum=r.Maximum;observe.Enabled=true
 source:=logger.Source{Contents:r.Source,PrettyPaths:logger.PrettyPaths{Rel:r.Path}}
 observe.Source=source
 log:=logger.NewDeferLog(logger.DeferLogAll,nil)
 loader:=api.LoaderJS
 options:=config.Options{IgnoreDCEAnnotations:true}
 if r.Language=="javascript" {
  if r.Mode=="module" { options.ModuleTypeData.Type=js_ast.ModuleESM_MJS } else if r.Mode!="script" { result.Disposition="invalid_input";return }
  tree,ok:=js_parser.Parse(log,source,js_parser.OptionsFromConfig(&options))
  if !ok { result.Disposition="invalid_input" }
  moduleSyntax:=tree.ExportKeyword.Len!=0||tree.TopLevelAwaitKeyword.Len!=0||tree.ExportsKind==js_ast.ExportsESM||tree.ExportsKind==js_ast.ExportsESMWithDynamicFallback
  for _,record:=range tree.ImportRecords { if record.Kind==ast.ImportStmt { moduleSyntax=true };result.Imports=append(result.Imports,observe.ImportRange(record.Path.Text,strconv.Itoa(int(record.Kind)),int(record.Range.Loc.Start),int(record.Range.End()))) }
  if r.Mode=="script"&&moduleSyntax { result.Disposition="invalid_input";result.Diagnostics=append(result.Diagnostics,"module syntax in explicit script mode") }
 } else if r.Language=="css" {
  if r.Mode!="stylesheet"&&!observe.ControlCSS { result.Disposition="invalid_input";return };if observe.ControlCSS&&(r.Transform||r.Minify){result.Disposition="invalid_input";return};loader=api.LoaderCSS
  tree:=css_parser.Parse(log,source,css_parser.OptionsFromConfig(config.LoaderCSS,&options))
  for _,record:=range tree.ImportRecords { result.Imports=append(result.Imports,observe.ImportRange(record.Path.Text,strconv.Itoa(int(record.Kind)),int(record.Range.Loc.Start),int(record.Range.End()))) }
  if observe.ControlCSS&&!observe.ControlComplete { result.Disposition="unsupported";result.Diagnostics=append(result.Diagnostics,"required original control CSS observer absent") }
 } else { result.Disposition="unsupported";return }
 for _,message:=range log.Done(){
  if message.Kind!=logger.Error&&message.Kind!=logger.Warning{continue}
  id:=logger.MsgIDToString(message.ID);result.Diagnostics=append(result.Diagnostics,id+": "+message.Data.Text)
  if message.Kind==logger.Error||isRecovery(id)||observe.ControlCSS{result.Disposition="invalid_input"}
  if r.Transform&&id=="unsupported-@charset"&&result.Disposition=="completed"{result.Disposition="unsupported";result.Diagnostics=append(result.Diagnostics,"Non-UTF8 CSS encoding is parsed/indexed but is outside the declared UTF8 transformation policy")}
 }
 if r.Transform { for _,request:=range append(result.Imports,observe.Imports...) { if request.Kind=="unresolved-dynamic-import" { result.Disposition="dependency_incomplete";result.Diagnostics=append(result.Diagnostics,"dynamic import has no finite static authorized request closure") } } }
 observe.Enabled=false
 if result.Disposition!="completed"||!r.Transform { return }
 // No bundling, identifier renaming, tree shaking, TS/JSX, drop/define/pure,
 // source maps, filesystem resolution or target lowering.
 transform:=api.Transform(r.Source,api.TransformOptions{Loader:loader,Target:api.ESNext,Platform:api.PlatformNeutral,Format:api.FormatDefault,TreeShaking:api.TreeShakingFalse,IgnoreAnnotations:true,MinifyWhitespace:r.Minify,MinifySyntax:r.Minify,MinifyIdentifiers:false,LegalComments:api.LegalCommentsInline,Charset:api.CharsetUTF8,LogLevel:api.LogLevelSilent,Sourcefile:r.Path})
 for _,message:=range transform.Errors { result.Disposition="invalid_input";result.Diagnostics=append(result.Diagnostics,message.Text) }
 for _,message:=range transform.Warnings { if isRecovery(message.ID){result.Disposition="invalid_input"};result.Diagnostics=append(result.Diagnostics,message.ID+": "+message.Text) }
 if result.Disposition=="completed" { result.Output=string(transform.Code) }
 return
}
func main() {
 // Outer Rust provider supplies bounded exact bytes and enforces deadlines.
 raw,err:=io.ReadAll(io.LimitReader(os.Stdin,64*1024*1024+1));if err!=nil||len(raw)>64*1024*1024 { os.Exit(2) }
 var r Request
 decoder:=json.NewDecoder(bytesReader(raw));decoder.DisallowUnknownFields()
 if decoder.Decode(&r)!=nil { os.Exit(2) };var trailing interface{};if decoder.Decode(&trailing)!=io.EOF { os.Exit(2) }
 if json.NewEncoder(os.Stdout).Encode(evaluate(r))!=nil { os.Exit(3) }
}
// A reader over already bounded bytes, without source re-encoding.
type reader struct { bytes []byte }
func bytesReader(b []byte)*reader{return &reader{b}}
func(r *reader)Read(b []byte)(int,error){if len(r.bytes)==0{return 0,io.EOF};n:=copy(b,r.bytes);r.bytes=r.bytes[n:];return n,nil}
func isRecovery(id string)bool{
 switch id{case "css-syntax-error","invalid-@charset","invalid-@import","invalid-@layer","invalid-calc","js-comment-in-css":return true}
 return false
}
