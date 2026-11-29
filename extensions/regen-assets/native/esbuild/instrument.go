// SPDX-License-Identifier: Apache-2.0
// Build-time source transformation, never a parser used for asset input.
// Run explicitly with the selected compiler in a disposable esbuild source copy.
package main
import (
 "bytes"
 "crypto/sha256"
 "encoding/hex"
 "encoding/json"
 "fmt"
 "go/ast"
 "go/format"
 "go/parser"
 "go/token"
 "os"
 "path/filepath"
 "sort"
 "strconv"
 "strings"
)
type Binding struct { ID string `json:"id"`; SHA string `json:"sha256"` }
func die(err error) { if err!=nil { panic(err) } }
func statements(text string) []ast.Stmt {
 f,e:=parser.ParseFile(token.NewFileSet(),"hook.go","package x; func hook(){"+text+"}",0); die(e)
 return f.Decls[0].(*ast.FuncDecl).Body.List
}
func boundFile(root, relative string) string {
 if !filepath.IsLocal(relative)||relative=="."||filepath.ToSlash(filepath.Clean(relative))!=relative {
  panic("noncanonical selected source member")
 }
 path:=root
 parts:=strings.Split(relative,"/")
 for index,part:=range parts {
  path=filepath.Join(path,part); info,err:=os.Lstat(path);die(err)
  if info.Mode()&os.ModeSymlink!=0||(index+1<len(parts)&&!info.IsDir()) {
   panic("selected source path traverses a link/nondirectory")
  }
  if index+1==len(parts)&&!info.Mode().IsRegular(){panic("selected source is not a regular file")}
 }
 return path
}
func main() {
 if len(os.Args)!=3 { panic("usage: instrument ABS_DISPOSABLE_SOURCE EXACT_GRAMMAR_SOURCE_INVENTORY_JSON") }
 root:=os.Args[1]; if !filepath.IsAbs(root) { panic("source path must be absolute") }
 canonical,e:=filepath.EvalSymlinks(root);die(e)
 info,e:=os.Lstat(root);die(e)
 if canonical!=root||!info.IsDir()||info.Mode().Perm()!=0700 {
  panic("canonical private disposable source root required")
 }
 raw,e:=os.ReadFile(os.Args[2]); die(e)
 var bindings []Binding; die(json.Unmarshal(raw,&bindings)); expected:=map[string]string{}
 const prefix="esbuild@609683d892977362a0f99026cb74b96263d728a9/"
 for _,b:=range bindings { if strings.HasPrefix(b.ID,prefix) { expected[strings.TrimPrefix(b.ID,prefix)]=b.SHA } }
 touched:=map[string]string{}
 hooks:=map[string]bool{}
 for _,rel:=range []string{"internal/js_parser/js_parser.go","internal/css_parser/css_parser.go","internal/js_lexer/js_lexer.go","internal/css_ast/css_ast.go","internal/css_printer/css_printer.go"} {
  if _,ok:=expected[rel];!ok { panic("required selected source binding missing: "+rel) }
 }
 // Admit exact selected grammar sources, not every implementation file in a
 // directory. The separately bound complete compiler source closure may also
 // contain TS/JSX implementation; it does not expand LoaderJS grammar admission.
 selected:=[]string{}
 for rel:=range expected {
  switch filepath.ToSlash(filepath.Dir(rel)) {
  case "internal/js_parser","internal/css_parser","internal/js_lexer","internal/css_ast","internal/css_printer":
   if strings.HasSuffix(rel,".go")&&!strings.HasSuffix(rel,"_test.go"){selected=append(selected,rel)}
  }
 }
 sort.Strings(selected)
 for _,rel:=range selected {
   directory:=filepath.ToSlash(filepath.Dir(rel))
   path:=boundFile(root,rel); source,e:=os.ReadFile(path); die(e)
   sum:=sha256.Sum256(source); if expected[rel]!=hex.EncodeToString(sum[:]) { panic("changed selected upstream source: "+rel) }
   fileset:=token.NewFileSet(); tree,e:=parser.ParseFile(fileset,path,source,parser.ParseComments); die(e)
   changed:=preserveOpaque(tree,directory)
   for _,decl:=range tree.Decls {
    fn,ok:=decl.(*ast.FuncDecl); if !ok||fn.Body==nil { continue }
    if directory=="internal/css_parser"&&fn.Name.Name=="convertTokensHelper" {
     controlQuotedURLRange(fn);changed=true;hooks["css/control-quoted-url-range"]=true
    }
    if fn.Recv!=nil&&len(fn.Recv.List)==1 {
     receiver:=fn.Recv.List[0]; ptr,ok:=receiver.Type.(*ast.StarExpr)
     if !ok { continue }; typ,ok:=ptr.X.(*ast.Ident); if !ok { continue }
     production:=typ.Name=="parser"&&strings.HasPrefix(fn.Name.Name,"parse")
     tokenTransition:=typ.Name=="Lexer"&&(fn.Name.Name=="Next"||fn.Name.Name=="ScanRegExp"||fn.Name.Name=="RescanCloseBraceAsTemplateToken")
     if !production&&!tokenTransition { continue }
     if len(receiver.Names)!=1 { panic("selected native hook requires a named receiver: "+rel+"/"+fn.Name.Name) }
     r:=receiver.Names[0].Name
     if typ.Name=="parser"&&strings.HasPrefix(fn.Name.Name,"parse") {
      var hook string
      if directory=="internal/js_parser" {
       hook=fmt.Sprintf("regenStart := int(%s.lexer.Loc().Start); defer func(){ regen_observe.Production(%q,regenStart,int(%s.lexer.Loc().Start)) }()",r,"js/"+fn.Name.Name,r)
      } else if directory=="internal/css_parser" {
       hook=fmt.Sprintf("regenStart := %s.index; defer func(){ if regenStart<len(%s.tokens) && %s.index<len(%s.tokens) { regen_observe.Production(%q,int(%s.tokens[regenStart].Range.Loc.Start),int(%s.tokens[%s.index].Range.Loc.Start)) } }()",r,r,r,r,"css/"+fn.Name.Name,r,r,r)
       if fn.Name.Name=="parseAtRule"{hook+=fmt.Sprintf("; defer func(){ if regen_observe.ControlCSS && regenStart<len(%s.tokens) && %s.index>regenStart && %s.index<=len(%s.tokens){regen_observe.ControlAtRule(int(%s.tokens[regenStart].Range.Loc.Start),int(%s.tokens[%s.index-1].Range.End()))} }()",r,r,r,r,r,r,r)}
      }
      if hook!="" { fn.Body.List=append(statements("if regen_observe.Enabled { "+hook+" }"),fn.Body.List...); changed=true;hooks[directory+"/"+fn.Name.Name]=true }
     }
     if typ.Name=="Lexer"&&(fn.Name.Name=="Next"||fn.Name.Name=="ScanRegExp"||fn.Name.Name=="RescanCloseBraceAsTemplateToken") {
      hook:=fmt.Sprintf("if regen_observe.Enabled { regenPrevious := int(%s.Token); defer func(){ regen_observe.JSToken(%q,regenPrevious,int(%s.Token),int(%s.Range().Loc.Start),int(%s.Range().End())) }() }",r,"js/"+fn.Name.Name,r,r,r)
      fn.Body.List=append(statements(hook),fn.Body.List...); changed=true;hooks[directory+"/"+fn.Name.Name]=true
     }
    }
    if fn.Name.Name=="Parse"&&fn.Recv==nil {
     if directory=="internal/css_parser" {
      ast.Inspect(fn.Body,func(node ast.Node)bool{
       if field,ok:=node.(*ast.KeyValueExpr);ok {
        if key,ok:=field.Key.(*ast.Ident);ok&&key.Name=="RecordAllComments" {
         field.Value=&ast.BinaryExpr{X:&ast.SelectorExpr{X:ast.NewIdent("regen_observe"),Sel:ast.NewIdent("Enabled")},Op:token.LOR,Y:field.Value}; changed=true
         hooks["css/RecordAllComments"]=true
        }
       }
       return true
      })
     }
     list:=[]ast.Stmt{}
     for _,stmt:=range fn.Body.List {
      list=append(list,stmt)
      assignment,ok:=stmt.(*ast.AssignStmt); if !ok||len(assignment.Lhs)!=1 { continue }
      lhs,ok:=assignment.Lhs[0].(*ast.Ident); if !ok { continue }
      if directory=="internal/css_parser"&&lhs.Name=="result" {
       list=append(list,statements("if regen_observe.Enabled { for _,token := range result.Tokens { regen_observe.Token(int(token.Kind),int(token.Range.Loc.Start),int(token.Range.End())) }; for _,comment := range result.AllComments { regen_observe.Range(\"lexical_trivia\",\"css/comment\",int(comment.Loc.Start),int(comment.End())) } }")...); changed=true
       hooks["css/original-token-kinds"]=true
      }
      if directory=="internal/js_parser"&&lhs.Name=="stmts" {
       list=append(list,statements("regen_observe.Snapshot(stmts); regen_observe.Snapshot(p.symbols); regen_observe.Snapshot(p.allocatedNames); regen_observe.Snapshot(p.currentScope); regen_observe.Snapshot(p.importRecords); for _,comment := range p.lexer.AllComments { regen_observe.Range(\"lexical_trivia\",\"js/comment\",int(comment.Loc.Start),int(comment.End())) }")...); changed=true
       hooks["js/original-before-visit-snapshot"]=true
      }
      if directory=="internal/css_parser"&&lhs.Name=="rules" {
       list=append(list,statements("regen_observe.ObserveControlCSS(rules,p.importRecords); regen_observe.Snapshot(rules); regen_observe.Snapshot(p.importRecords)")...); changed=true
       hooks["css/original-before-visit-snapshot"]=true
      }
     }
     fn.Body.List=list
    }
   }
   if !changed { continue }
   // The original source binding was checked before any AST transformation.
   if directory!="internal/css_ast"&&directory!="internal/css_printer"{
    imp:=&ast.ImportSpec{Path:&ast.BasicLit{Kind:token.STRING,Value:strconv.Quote("github.com/evanw/esbuild/internal/regen_observe")}}
    tree.Decls=append([]ast.Decl{&ast.GenDecl{Tok:token.IMPORT,Specs:[]ast.Spec{imp}}},tree.Decls...)
   }
   var output bytes.Buffer; die(format.Node(&output,fileset,tree)); die(os.WriteFile(boundFile(root,rel),output.Bytes(),0600))
   result:=sha256.Sum256(output.Bytes()); touched[rel]=hex.EncodeToString(result[:])
 }
 for _,hook:=range []string{"internal/js_parser/parseExpr","internal/css_parser/parseAtRule","internal/js_lexer/Next","internal/js_lexer/ScanRegExp","internal/js_lexer/RescanCloseBraceAsTemplateToken","css/RecordAllComments","css/original-token-kinds","css/control-quoted-url-range","js/original-before-visit-snapshot","css/original-before-visit-snapshot"} {
  if !hooks[hook] { panic("required selected instrumentation seam missing: "+hook) }
 }
 result,e:=json.MarshalIndent(touched,"","  "); die(e); _,e=os.Stdout.Write(result); die(e)
}
// The native converted-url branch has already recognized exactly one string.
// Its original lexer tokens retain quotes/escapes and their true byte extent;
// the converted AST token has only a decoded value and cannot supply a length.
func controlQuotedURLRange(fn *ast.FuncDecl) {
 hits:=0
 ast.Inspect(fn.Body,func(node ast.Node)bool{
  field,ok:=node.(*ast.KeyValueExpr);if !ok{return true}
  key,ok:=field.Key.(*ast.Ident);if !ok||key.Name!="Range"{return true}
  selector,ok:=field.Value.(*ast.SelectorExpr);if !ok||selector.Sel.Name!="Range"{return true}
  index,ok:=selector.X.(*ast.IndexExpr);if !ok{return true}
  original,ok:=index.X.(*ast.Ident);if !ok||original.Name!="original"{return true}
  zero,ok:=index.Index.(*ast.BasicLit);if !ok||zero.Kind!=token.INT||zero.Value!="0"{return true}
  value,err:=parser.ParseExpr(`func() logger.Range {
   if regen_observe.ControlCSS {
    for _, originalToken := range original {
     if originalToken.Kind == css_lexer.TWhitespace { continue }
     if originalToken.Kind != css_lexer.TString { panic("control CSS quoted URL token changed") }
     return originalToken.Range
    }
    panic("control CSS quoted URL token absent")
   }
   return original[0].Range
  }()`)
  die(err);field.Value=value;hits++;return false
 })
 if hits!=1{panic("required selected quoted URL range seam changed")}
}
// Unknown at-rule bodies have no admitted inner grammar. The genuine parser
// supplies their consumed native token extent; the genuine printer copies that
// exact original slice. Never normalize or deduplicate opaque custom syntax.
func preserveOpaque(tree *ast.File,directory string)bool{
 changed:=false
 if directory=="internal/css_ast"{
  for _,declaration:=range tree.Decls{
   if group,ok:=declaration.(*ast.GenDecl);ok{for _,spec:=range group.Specs{if typ,ok:=spec.(*ast.TypeSpec);ok&&typ.Name.Name=="RUnknownAt"{body:=typ.Type.(*ast.StructType);body.Fields.List=append(body.Fields.List,&ast.Field{Names:[]*ast.Ident{ast.NewIdent("RegenRaw")},Type:ast.NewIdent("string")});changed=true}}}
   if fn,ok:=declaration.(*ast.FuncDecl);ok&&fn.Recv!=nil&&len(fn.Recv.List)==1{
    if ptr,ok:=fn.Recv.List[0].Type.(*ast.StarExpr);ok{if typ,ok:=ptr.X.(*ast.Ident);ok&&typ.Name=="RUnknownAt"{
     if fn.Name.Name=="Equal"{fn.Body.List=statements("return false");changed=true}
     if fn.Name.Name=="Hash"{fn.Body.List=statements("return 0,false");changed=true}
    }}
   }
  }
 }
 if directory=="internal/css_parser"{
  for _,declaration:=range tree.Decls{if fn,ok:=declaration.(*ast.FuncDecl);ok&&fn.Recv!=nil&&fn.Name.Name=="parseAtRule"{
   if len(fn.Type.Results.List)!=1||len(fn.Type.Results.List[0].Names)!=0{panic("changed native at-rule return seam")}
   fn.Type.Results.List[0].Names=[]*ast.Ident{ast.NewIdent("regenRule")}
   hook:=`regenOpaqueStart:=p.index;defer func(){if opaque,ok:=regenRule.Data.(*css_ast.RUnknownAt);ok{
    if regenOpaqueStart<0||regenOpaqueStart>=len(p.tokens)||p.index<=regenOpaqueStart||p.index>len(p.tokens){panic("regen opaque native token extent")}
    start:=p.tokens[regenOpaqueStart].Range.Loc.Start;end:=p.tokens[p.index-1].Range.End()
    if start<0||end<start||int(end)>len(p.source.Contents){panic("regen opaque original source extent")}
    opaque.RegenRaw=p.source.Contents[start:end]
    if regen_observe.Enabled{regen_observe.Range("syntax","css/opaque-original-source",int(start),int(end))}
   }}()`
   fn.Body.List=append(statements(hook),fn.Body.List...);changed=true
  }}
 }
 if directory=="internal/css_printer"{
  ast.Inspect(tree,func(node ast.Node)bool{
   clause,ok:=node.(*ast.CaseClause);if !ok{return true}
   for _,expression:=range clause.List{if ptr,ok:=expression.(*ast.StarExpr);ok{if typ,ok:=ptr.X.(*ast.SelectorExpr);ok&&typ.Sel.Name=="RUnknownAt"{clause.Body=statements(`if r.RegenRaw==""{panic("regen opaque rule lacks original native source")};p.print(r.RegenRaw)`);changed=true}}}
   return true
  })
 }
 return changed
}
