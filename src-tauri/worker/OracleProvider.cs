// Oracle's managed provider runs only in the isolated database worker.
// The transport, transaction coordinator and cancellation policy remain shared.
using System;
using System.Data;
using System.Data.Common;
using System.Data.Odbc;
using System.Globalization;
using System.Text;
using System.Collections.Generic;
using System.Web.Script.Serialization;
using Oracle.ManagedDataAccess.Client;
using Oracle.ManagedDataAccess.Types;

static class OracleProvider {
    static void RoutineTrace(string stage) {
#if SAFESQL_WORKER_TEST
        if(Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_ERRORS")=="1")Console.Error.WriteLine("ROUTINE_STAGE="+stage);
#endif
    }
    static void RoutineBeforeExecute() {
#if SAFESQL_WORKER_TEST
        if(Environment.GetEnvironmentVariable("SAFESQL_WORKER_TEST_ROUTINE_PRE_EXEC_DELAY")=="1")System.Threading.Thread.Sleep(1800);
#endif
    }
    public static string Stage(DbCommand command,string id,Action<string> send,Func<bool> stopped) {
        var names=new List<string>();var affinities=new List<string>();var types=new List<string>();var rows=new List<object[]>();
        var serializer=new JavaScriptSerializer{MaxJsonLength=16*1024*1024};long total=0,chunkBytes=0;int count=0,chunks=0;
        using(var reader=command.ExecuteReader(CommandBehavior.SequentialAccess)) {
            if(reader.FieldCount<1||reader.FieldCount>1024)throw new InvalidOperationException("Oracle column limit");
            for(int i=0;i<reader.FieldCount;i++) {
                string type=reader.GetDataTypeName(i).ToUpperInvariant();
                if(reader.GetProviderSpecificFieldType(i)==typeof(OracleDecimal))type="NUMBER";
                if(!(type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC"||type=="VARCHAR2"||type=="VARCHAR"||type=="NVARCHAR2"||type=="CHAR"||type=="NCHAR"||type=="CLOB"||type=="NCLOB"||type=="DATE"||type=="TIMESTAMP"))throw new NotSupportedException("Oracle staging type is not verified: "+type);
                string name=reader.GetName(i);if(String.IsNullOrEmpty(name)||name.IndexOf('\0')>=0)throw new InvalidOperationException();
                Type field=reader.GetFieldType(i);
                bool integer=type=="NUMBER" && (field==typeof(byte)||field==typeof(short)||field==typeof(int)||field==typeof(long));
                names.Add(name);types.Add(type);affinities.Add(integer?"integer":type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC"?"decimal":"text");
            }
            while(reader.Read()) {
                if(stopped())throw new OperationCanceledException();
                if(count>=100000)throw new InvalidOperationException("Oracle stage row limit");
                var row=new object[names.Count];long rowBytes=(long)names.Count*64+32;
                for(int i=0;i<row.Length;i++) {
                    if(reader.IsDBNull(i)){row[i]=new{t="null",v=(string)null};continue;}
                    string type=types[i],value;
                    if(type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC")value=Number(reader,i);
                    else if(type=="DATE"||type=="TIMESTAMP")value=Date(reader,i);
                    else {bool clipped;value=Text(reader,i,1000000,out clipped);if(clipped)throw new InvalidOperationException("Oracle stage cell limit");}
                    int bytes=new UTF8Encoding(false,true).GetByteCount(value);if(bytes>1000000)throw new InvalidOperationException("Oracle stage cell size limit");
                    if(affinities[i]=="integer")Int64.Parse(value,CultureInfo.InvariantCulture);
                    rowBytes+=bytes;row[i]=new{t=affinities[i],v=value};
                }
                total+=rowBytes;if(total>64L*1024*1024)throw new InvalidOperationException("Oracle stage size limit");
                rows.Add(row);count++;chunkBytes+=rowBytes;
                if(rows.Count>=256||chunkBytes>=256*1024){send("STAGE_CHUNK\t"+id+"\t"+chunks+"\t"+Convert.ToBase64String(Encoding.UTF8.GetBytes(serializer.Serialize(new{columns=names,affinities=affinities,rows=rows}))));chunks++;rows.Clear();chunkBytes=0;}
            }
        }
        if(stopped())throw new OperationCanceledException();
        if(rows.Count>0||chunks==0){send("STAGE_CHUNK\t"+id+"\t"+chunks+"\t"+Convert.ToBase64String(Encoding.UTF8.GetBytes(serializer.Serialize(new{columns=names,affinities=affinities,rows=rows}))));chunks++;}
        return serializer.Serialize(new{chunks=chunks,truncated=false});
    }
    static string Attribute(OdbcConnectionStringBuilder settings,string name) {
        object value;
        if(!settings.TryGetValue(name,out value))return "";
        string text=Convert.ToString(value,CultureInfo.InvariantCulture);
        if(text.Length>=2 && text[0]=='{' && text[text.Length-1]=='}')text=text.Substring(1,text.Length-2).Replace("}}","}");
        return text;
    }
    public static DbConnection CreateConnection(OdbcConnectionStringBuilder settings) {
        var builder=new OracleConnectionStringBuilder();
        builder.DataSource=Attribute(settings,"DBQ");
        builder.UserID=Attribute(settings,"UID");
        if(builder.UserID.Length==0)builder.UserID=Attribute(settings,"User ID");
        builder.Password=Attribute(settings,"PWD");
        if(builder.Password.Length==0)builder.Password=Attribute(settings,"Password");
        builder.Pooling=false;
        builder.ConnectionTimeout=20;
        if(builder.DataSource.Length==0 || builder.UserID.Length==0)throw new FormatException();
        return new OracleConnection(builder.ConnectionString);
    }
    public static DbParameter Parameter(object value) {
        var parameter=new OracleParameter();
        if(value is string) {
            string text=(string)value;
            parameter.OracleDbType=text.Length>2000 || Encoding.UTF8.GetByteCount(text)>4000?OracleDbType.NClob:OracleDbType.NVarchar2;
            parameter.Size=Math.Max(1,text.Length);
        }
        parameter.Value=value;return parameter;
    }
    public static void AfterOpen(DbConnection connection) {
        foreach(string setting in new[]{"NLS_CALENDAR='GREGORIAN'","NLS_NUMERIC_CHARACTERS='.,'","NLS_DATE_FORMAT='YYYY-MM-DD HH24:MI:SS'","NLS_TIMESTAMP_FORMAT='YYYY-MM-DD HH24:MI:SS.FF9'","NLS_TIMESTAMP_TZ_FORMAT='YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM'"}) {
            using(var command=connection.CreateCommand()){command.CommandTimeout=20;command.CommandText="ALTER SESSION SET "+setting;command.ExecuteNonQuery();}
        }
    }
    public static string Number(DbDataReader reader,int ordinal) {
        var oracle=(OracleDataReader)reader;
        var number=oracle.GetOracleDecimal(ordinal);
        if(number.IsNull)return null;
        return number.ToString();
    }
    public static string Text(DbDataReader reader,int ordinal,int maximum,out bool clipped) {
        string type=reader.GetDataTypeName(ordinal).ToUpperInvariant();string value;
        var oracle=(OracleDataReader)reader;
        if(type=="CLOB"||type=="NCLOB") {
            var text=new StringBuilder();var buffer=new char[4096];
            using(var lob=oracle.GetOracleClob(ordinal)) {
                while(text.Length<maximum*2+2) {
                    int count=lob.Read(buffer,0,Math.Min(buffer.Length,maximum*2+2-text.Length));
                    if(count==0)break;text.Append(buffer,0,count);
                }
            }
            value=text.ToString();
        } else {
            long length=reader.GetChars(ordinal,0,null,0,0);
            if(length<0 || length>maximum*2+2)throw new InvalidOperationException("Oracle text length exceeds limit");
            value=reader.GetString(ordinal);
        }
        int position=0,scalars=0;
        while(position<value.Length && scalars<maximum){if(Char.IsHighSurrogate(value[position])&&position+1<value.Length&&Char.IsLowSurrogate(value[position+1]))position+=2;else position++;scalars++;}
        clipped=position<value.Length;
        string result=clipped?value.Substring(0,position)+"…(切り詰め)":value;
        new UTF8Encoding(false,true).GetByteCount(result);return result;
    }
    public static string Date(DbDataReader reader,int ordinal) {
        var oracle=(OracleDataReader)reader;
        string type=reader.GetDataTypeName(ordinal).ToUpperInvariant();
        Type provider=reader.GetProviderSpecificFieldType(ordinal);
        if(provider==typeof(OracleTimeStampTZ)||provider==typeof(OracleTimeStampLTZ)) {
            var value=provider==typeof(OracleTimeStampTZ)?oracle.GetOracleTimeStampTZ(ordinal):oracle.GetOracleTimeStampLTZ(ordinal).ToOracleTimeStampTZ();
            TimeSpan offset=value.GetTimeZoneOffset();
            return String.Format(CultureInfo.InvariantCulture,"{0:D4}-{1:D2}-{2:D2} {3:D2}:{4:D2}:{5:D2}.{6:D9}{7}{8:D2}:{9:D2}",value.Year,value.Month,value.Day,value.Hour,value.Minute,value.Second,value.Nanosecond,offset.Ticks<0?"-":"+",Math.Abs((int)offset.TotalMinutes)/60,Math.Abs((int)offset.TotalMinutes)%60);
        }
        if(type.StartsWith("TIMESTAMP")) {
            var value=oracle.GetOracleTimeStamp(ordinal);
            return String.Format(CultureInfo.InvariantCulture,"{0:D4}-{1:D2}-{2:D2} {3:D2}:{4:D2}:{5:D2}.{6:D9}",value.Year,value.Month,value.Day,value.Hour,value.Minute,value.Second,value.Nanosecond);
        }
        return reader.GetDateTime(ordinal).ToString("yyyy-MM-dd HH:mm:ss",CultureInfo.InvariantCulture);
    }
    public sealed class TransactionChangedException : Exception { }
    sealed class RoutineArgument { public string Name, Direction, Type; public bool Defaulted; }
    sealed class RoutinePlan { public string Name; public List<string> Expressions; public List<RoutineArgument> Arguments; }
    static List<string> RoutineExpressions(string text) {
        var result=new List<string>();if(text.Trim().Length==0)return result;
        int depth=0,start=0;bool quote=false,ident=false;
        for(int i=0;i<text.Length;i++) {
            char c=text[i];
            if(ident){if(c=='"'){if(i+1<text.Length&&text[i+1]=='"')i++;else ident=false;}continue;}
            if(c=='\''){if(quote&&i+1<text.Length&&text[i+1]=='\''){i++;continue;}quote=!quote;continue;}
            if(quote)continue;if(c=='"'){ident=true;continue;}
            if((c=='-'&&i+1<text.Length&&text[i+1]=='-')||(c=='/'&&i+1<text.Length&&text[i+1]=='*'))return null;
            if(c=='(')depth++;else if(c==')'){depth--;if(depth<0)return null;}
            else if(c==','&&depth==0){result.Add(text.Substring(start,i-start));start=i+1;}
        }
        if(quote||ident||depth!=0)return null;result.Add(text.Substring(start));return result;
    }
    static int RoutineMarkers(string text) {
        int count=0;bool quote=false,ident=false;
        for(int i=0;i<text.Length;i++) {char c=text[i];
            if(ident){if(c=='"'){if(i+1<text.Length&&text[i+1]=='"')i++;else ident=false;}continue;}
            if(c=='\''){if(quote&&i+1<text.Length&&text[i+1]=='\''){i++;continue;}quote=!quote;}
            else if(!quote&&c=='"')ident=true;else if(!quote&&c=='?')count++;
        }return count;
    }
    static string[] RoutineNameParts(string name) {
        var parts=new List<string>();int i=0;
        while(i<name.Length){while(i<name.Length&&Char.IsWhiteSpace(name[i]))i++;
            var part=new StringBuilder();bool quoted=name[i]=='"';
            if(quoted){i++;while(i<name.Length){char c=name[i++];if(c=='"'){if(i<name.Length&&name[i]=='"'){part.Append('"');i++;}else break;}else part.Append(c);}}
            else while(i<name.Length&&name[i]!='.'&&!Char.IsWhiteSpace(name[i]))part.Append(name[i++]);
            parts.Add(quoted?part.ToString():part.ToString().ToUpperInvariant());
            while(i<name.Length&&Char.IsWhiteSpace(name[i]))i++;if(i<name.Length&&name[i]=='.')i++;
        }return parts.ToArray();
    }
    static void BindText(OracleCommand command,string value) {
        var p=new OracleParameter();p.OracleDbType=OracleDbType.Varchar2;p.Size=128;p.Value=(object)value??DBNull.Value;command.Parameters.Add(p);
    }
    static RoutinePlan PlanRoutine(OracleCommand command,Func<bool> stopped,Action<Action> mutate) {
        string ident="(?:[A-Z][A-Z0-9_$#]*|\"(?:[^\"]|\"\")+\")";
        var match=System.Text.RegularExpressions.Regex.Match(command.CommandText,@"^\s*CALL\s+("+ident+@"(?:\s*\.\s*"+ident+@"){0,2})\s*\((.*)\)\s*;?\s*$",System.Text.RegularExpressions.RegexOptions.IgnoreCase|System.Text.RegularExpressions.RegexOptions.Singleline|System.Text.RegularExpressions.RegexOptions.CultureInvariant);
        if(!match.Success)return null;
        string name=match.Groups[1].Value;var expressions=RoutineExpressions(match.Groups[2].Value);if(expressions==null)return null;
        string[] parts=RoutineNameParts(name);string original=command.CommandText;bool bindByName=command.BindByName;
        var saved=new List<OracleParameter>();mutate(()=>{foreach(OracleParameter p in command.Parameters)saved.Add(p);});
        var candidates=new Dictionary<string,List<RoutineArgument>>();
        try {
            mutate(()=>{command.Parameters.Clear();command.BindByName=false;command.CommandText="SELECT SYS_CONTEXT('USERENV','CURRENT_SCHEMA') FROM DUAL";});
            if(stopped())throw new OperationCanceledException();string schema=Convert.ToString(command.ExecuteScalar(),CultureInfo.InvariantCulture);
            if(String.IsNullOrEmpty(schema))throw new InvalidOperationException();
            string owner=parts.Length==1?schema:parts[0],obj=parts[parts.Length-1],pkg=parts.Length==3?parts[1]:null,alternative=parts.Length==2?parts[0]:null;
            mutate(()=>{command.CommandText="SELECT owner,package_name,subprogram_id,argument_name,position,in_out,data_type,defaulted FROM all_arguments WHERE object_name=:p1 AND data_level=0 AND position>0 AND ((owner=:p2 AND NVL(package_name,'-')=NVL(:p3,'-')) OR (:p4 IS NOT NULL AND owner=:p5 AND package_name=:p6)) ORDER BY owner,package_name,subprogram_id,sequence";
                BindText(command,obj);BindText(command,owner);BindText(command,pkg);BindText(command,alternative);BindText(command,schema);BindText(command,alternative);});
            if(stopped())throw new OperationCanceledException();
            using(var reader=command.ExecuteReader())while(reader.Read()) {
                string key=reader.GetString(0)+"/"+(reader.IsDBNull(1)?"":reader.GetString(1))+"/"+reader.GetInt32(2).ToString(CultureInfo.InvariantCulture);
                List<RoutineArgument> args;if(!candidates.TryGetValue(key,out args)){args=new List<RoutineArgument>();candidates.Add(key,args);}
                if(reader.GetInt32(4)!=args.Count+1)throw new InvalidOperationException();
                args.Add(new RoutineArgument{Name=reader.IsDBNull(3)?null:reader.GetString(3),Direction=reader.GetString(5),Type=reader.IsDBNull(6)?null:reader.GetString(6),Defaulted=!reader.IsDBNull(7)&&reader.GetString(7)=="Y"});
                if(args.Count>1024||candidates.Count>128)throw new InvalidOperationException();
            }
        } finally {if(!stopped())mutate(()=>{command.Parameters.Clear();foreach(var p in saved)command.Parameters.Add(p);command.CommandText=original;command.BindByName=bindByName;});}
        var matches=new List<List<RoutineArgument>>();foreach(var candidate in candidates.Values){if(candidate.Count<expressions.Count)continue;bool eligible=true;for(int i=expressions.Count;i<candidate.Count;i++)if(!candidate[i].Defaulted||candidate[i].Direction.Contains("OUT"))eligible=false;if(eligible)matches.Add(candidate);}
        if(matches.Count==0)return null;
        if(matches.Count!=1){bool output=false;foreach(var args in matches)foreach(var a in args)if(a.Direction.Contains("OUT"))output=true;if(!output)return null;throw new InvalidOperationException("Ambiguous routine");}
        bool hasOutput=false;foreach(var a in matches[0])if(a.Direction.Contains("OUT"))hasOutput=true;
        return hasOutput?new RoutinePlan{Name=name,Expressions=expressions,Arguments=matches[0]}:null;
    }
    static OracleDbType RoutineOutputType(string type) {
        switch(type){case "NUMBER":case "INTEGER":case "PLS_INTEGER":case "BINARY_INTEGER":return OracleDbType.Decimal;
            case "VARCHAR2":case "CHAR":return OracleDbType.Varchar2;case "NVARCHAR2":case "NCHAR":return OracleDbType.NVarchar2;
            case "DATE":return OracleDbType.Date;case "TIMESTAMP":return OracleDbType.TimeStamp;case "REF CURSOR":return OracleDbType.RefCursor;
            default:throw new NotSupportedException("Unsupported output type");}
    }
    static string RoutineMarker(OracleCommand command,bool create,Func<bool> stopped,Action<Action> mutate) {
        string sql=command.CommandText;bool byName=command.BindByName;var saved=new List<OracleParameter>();mutate(()=>{foreach(OracleParameter p in command.Parameters)saved.Add(p);});
        try {var marker=new OracleParameter();marker.OracleDbType=OracleDbType.Varchar2;marker.Size=128;marker.Direction=ParameterDirection.Output;
            mutate(()=>{command.Parameters.Clear();command.BindByName=false;command.CommandText="BEGIN :veq_marker := DBMS_TRANSACTION.LOCAL_TRANSACTION_ID("+(create?"TRUE":"FALSE")+"); END;";command.Parameters.Add(marker);});
            if(stopped())throw new OperationCanceledException();command.ExecuteNonQuery();return marker.Value==null||marker.Value==DBNull.Value||marker.Value is OracleString&&((OracleString)marker.Value).IsNull?null:Convert.ToString(marker.Value,CultureInfo.InvariantCulture);
        }finally{if(!stopped())mutate(()=>{command.Parameters.Clear();foreach(var p in saved)command.Parameters.Add(p);command.CommandText=sql;command.BindByName=byName;});}
    }
    static object RoutineCell(object value) {
        if(value==null||value==DBNull.Value)return new{t="null",v=(string)null};
        if(value is OracleDecimal){var n=(OracleDecimal)value;if(n.IsNull)return new{t="null",v=(string)null};return new{t="decimal",v=n.ToString()};}
        if(value is OracleString){var s=(OracleString)value;if(s.IsNull)return new{t="null",v=(string)null};value=s.Value;}
        if(value is OracleDate){var d=(OracleDate)value;if(d.IsNull)return new{t="null",v=(string)null};value=d.Value;}
        if(value is OracleTimeStamp){var d=(OracleTimeStamp)value;if(d.IsNull)return new{t="null",v=(string)null};value=d.Value;}
        if(value is DateTime)return new{t="text",v=((DateTime)value).ToString("yyyy-MM-dd HH:mm:ss.fffffff",CultureInfo.InvariantCulture)};
        if(value is decimal)return new{t="decimal",v=((decimal)value).ToString(CultureInfo.InvariantCulture)};
        string text=Convert.ToString(value,CultureInfo.InvariantCulture);if(text.Length>200000)throw new InvalidOperationException("Output limit");return new{t="text",v=text};
    }
    public static string Routine(DbCommand raw,string id,int maxRows,Action<string> send,Func<bool> stopped,Func<DbDataReader,string> readRows,Action<Action> mutate) {
        var command=(OracleCommand)raw;RoutineTrace("metadata");var plan=PlanRoutine(command,stopped,mutate);RoutineTrace("marker-before");string marker=command.Transaction==null?null:RoutineMarker(command,true,stopped,mutate);
        if(command.Transaction!=null&&marker==null)throw new InvalidOperationException("Transaction identity unavailable");
        if(plan==null){mutate(()=>Prepare(command));if(stopped())throw new OperationCanceledException();RoutineBeforeExecute();command.ExecuteNonQuery();if(marker!=null&&marker!=RoutineMarker(command,false,stopped,mutate))throw new TransactionChangedException();return "{\"chunks\":0,\"truncated\":false}";}
        var inputs=new List<OracleParameter>();mutate(()=>{foreach(OracleParameter p in command.Parameters)inputs.Add(p);command.Parameters.Clear();});
        var outputs=new List<OracleParameter>();var names=new List<string>();int input=0;var expr=new List<string>(plan.Expressions);
        mutate(()=>{for(int i=0;i<expr.Count;i++){
            var meta=plan.Arguments[i];string original=expr[i].Trim();
            if(meta.Direction.Contains("OUT")){
                if(original!="?"&&!original.Equals("NULL",StringComparison.OrdinalIgnoreCase))throw new NotSupportedException("OUT placeholder required");
                var type=RoutineOutputType(meta.Type);OracleParameter p;
                if(original=="?"){if(input>=inputs.Count)throw new InvalidOperationException();p=inputs[input++];}else p=new OracleParameter();
                p.OracleDbType=type;p.Direction=meta.Direction=="IN/OUT"?ParameterDirection.InputOutput:ParameterDirection.Output;
                if(type==OracleDbType.Varchar2||type==OracleDbType.NVarchar2)p.Size=32767;
                if(p.Direction==ParameterDirection.InputOutput&&original!="?")p.Value=DBNull.Value;
                command.Parameters.Add(p);outputs.Add(p);names.Add(meta.Name??("OUT_"+(i+1).ToString(CultureInfo.InvariantCulture)));expr[i]="?";
            }else{int n=RoutineMarkers(original);for(int j=0;j<n;j++){if(input>=inputs.Count)throw new InvalidOperationException();command.Parameters.Add(inputs[input++]);}}
        }});
        if(input!=inputs.Count)throw new InvalidOperationException();int cursors=0;foreach(var p in outputs)if(p.OracleDbType==OracleDbType.RefCursor)cursors++;
        if(cursors>0&&outputs.Count!=1)throw new NotSupportedException("Multiple cursor outputs unsupported");
        mutate(()=>{command.CommandText="BEGIN "+plan.Name+"("+String.Join(",",expr.ToArray())+"); END;";Prepare(command);});if(stopped())throw new OperationCanceledException();RoutineBeforeExecute();RoutineTrace("execute");command.ExecuteNonQuery();RoutineTrace("executed");
        var values=new List<object>();foreach(var p in outputs)values.Add(p.Value);
        if(marker!=null&&marker!=RoutineMarker(command,false,stopped,mutate))throw new TransactionChangedException();
        if(cursors==1){var cursor=values[0] as OracleRefCursor;if(cursor==null||cursor.IsNull)values[0]=DBNull.Value;else using(var reader=cursor.GetDataReader())return readRows(reader);}
        var row=new List<object>();foreach(var value in values)row.Add(RoutineCell(value));bool truncated=maxRows==0;
        var serializer=new JavaScriptSerializer{MaxJsonLength=16*1024*1024};var rows=new List<object>();if(!truncated)rows.Add(row);
        send("CHUNK\t"+id+"\t0\t"+Convert.ToBase64String(Encoding.UTF8.GetBytes(serializer.Serialize(new{columns=names,rows=rows,truncated=false}))));
        return serializer.Serialize(new{chunks=1,truncated=truncated});
    }
    public static void Prepare(DbCommand command) {
        var oracle=(OracleCommand)command;
        oracle.BindByName=false;
        if(command.Parameters.Count==0)return;
        // Preserve quoted literals, Oracle q-quotes, identifiers and comments.
        // Only transport-level positional question marks become Oracle binds.
        string sql=command.CommandText;var result=new StringBuilder();int bind=0;
        for(int i=0;i<sql.Length;i++) {
            char c=sql[i];
            if((c=='q'||c=='Q') && i+2<sql.Length && sql[i+1]=='\'') {
                char opening=sql[i+2],closing=opening=='['?']':opening=='('?')':opening=='{'?'}':opening=='<'?'>':opening;
                int end=i+3;while(end+1<sql.Length && !(sql[end]==closing && sql[end+1]=='\''))end++;
                if(end+1>=sql.Length)throw new FormatException();result.Append(sql,i,end+2-i);i=end+1;continue;
            }
            if(c=='\''||c=='"') {
                int end=i+1;bool closed=false;
                while(end<sql.Length){if(sql[end]==c){if(end+1<sql.Length&&sql[end+1]==c){end+=2;continue;}closed=true;break;}end++;}
                if(!closed)throw new FormatException();result.Append(sql,i,end+1-i);i=end;continue;
            }
            if(c=='-'&&i+1<sql.Length&&sql[i+1]=='-') {int end=sql.IndexOf('\n',i);if(end<0)end=sql.Length;result.Append(sql,i,end-i);i=end-1;continue;}
            if(c=='/'&&i+1<sql.Length&&sql[i+1]=='*') {int end=sql.IndexOf("*/",i+2,StringComparison.Ordinal);if(end<0)throw new FormatException();result.Append(sql,i,end+2-i);i=end+1;continue;}
            if(c=='?')result.Append(":veq_bind_"+(bind++).ToString(CultureInfo.InvariantCulture));else result.Append(c);
        }
        if(bind!=command.Parameters.Count)throw new FormatException();
        for(int i=0;i<bind;i++)command.Parameters[i].ParameterName="veq_bind_"+i.ToString(CultureInfo.InvariantCulture);
        command.CommandText=result.ToString();
    }
}
